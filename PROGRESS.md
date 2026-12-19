# Ferrinux — Progress Ledger

> Durable progress record for the mission defined in `AGENTS.md`.
> Read this file at startup and after any context compaction.
> Verify recorded claims against artifacts (paths below) before trusting them.

## Current resume state

> **EXECUTION POINTER (2026-12-19)**: functional-first track per AGENTS.md
> "Functional-first enforcement" — plan + audit in
> `docs/inventory/08-functional-obligations.md` (units F.1..F.12,
> dependency-ordered from the pinned start_kernel call graph). Golden
> log windows remain byte-exact regression gates but are NOT the
> roadmap; no new announcement-only units land. **F.1 (real initrd
> release) LANDED 2026-12-19** (image 0fc57af1…, matrix f1-a 20/20,
> evidence docs/evidence/f1-initrd-release-20261219/). **F.2 (printk
> log buffer — rust/kernel/printk) DEFAULT-BOOT LEG LANDED 2026-12-19**
> (crate + all 216 record() sites through vprintk_store/console flush;
> mb27 stats from the live ring; image ab0fd818…, matrix f2-a 20/20,
> evidence docs/evidence/f2-printk-logbuffer-20261219/; outstanding
> F.2 tails tracked in 08: LOG_CONT family, severity pins, dynamic-ring
> resize wiring, real timestamps with F.6). **F.3 (struct page /
> zones / free_area real objects) is the active unit — F.3a (object
> core: DWARF-pinned 64-byte struct page, flat VMEMMAP arena,
> Zone/free_area intrusive lists, full buddy merge core,
> memmap_init/reserved/memblock_free_all walks — oracle TRIANGLE
> C-oracle==count==object 558 lines; layout oracle build
> /home/jeremy/ferrinux-ref/builds/btf-20261218T135138Z) LANDED
> 2026-12-19 (matrix f3a-a 20/20 image 3df4faa0…). F.3b (payload
> memmap backing: memblock-allocated arena at the sparse_init site,
> REAL memmap_init + reserved-marking walks at the C
> free_low_memory_core_early order, object memblock_free_all with
> full-arena STATE + object-vs-count + post-free gates LIVE in the
> boot; matrix f3b-a 20/20 image 9e31b05c…) LANDED 2026-12-19. **F.3c
> (SPARSEMEM section era: rust/mm/page_alloc/src/sparse.rs —
> DWARF-pinned mem_section/mem_section_usage (56 B/section),
> EXTREME root/chunk tables, memory_present/memblocks_present/
> sparse_init walks through the LIVE memblock allocator, one
> PMD_SIZE memmap block per present section, usemap pageblock flags,
> section-backed PageArena, present-section state gate; 10 new host
> tests; matrix f3c-a 20/20 image 24570501…; m4096 meminfo reserved
> −32,740 K toward golden) LANDED 2026-12-19, **F.3d (consumer
> rewire: allocator seeded FROM the object free lists, count free-
> model demoted to the F.3e-retired equivalence witness; pageblock
> seed from the live usemap; the Memory: line reads the live
> NR_FREE_PAGES/totalram (buddy-lists-only semantics pinned from
> account_freepages); F.1's release performs the free_reserved_pages
> object legs + folds; check_meminfo [5] contract migrated to the
> buddy-era invariants; matrix f3d-b 20/20 image 81d7af10…)
> LANDED 2026-12-19, **F.3e (count free-path retirement: BuddyFreeModel
> + ListSink + boot_free_path_check + MB11_BUDDY_MODEL DELETED — the
> object path is the SOLE boot free; mobility fold re-homed to
> buddy::mobility_disabled_from_present; object+D21 cell gates
> re-anchored to the LIVE free_area.nr_free (per-zone-order Σ-mt —
> the f3e-a matrix halt re-taught that semantics from :822/:873;
> trigger record preserved); buddy-free oracle leg now the two-way
> C↔object DIFF-PASS 558 lines, alloc-oracle layout-back re-anchored
> to object seeding DIFF-PASS 260 lines; 2 count-test files retired
> (workspace 581→572 = exact), corpus test migrated 1:1; matrix
> f3e-b 20/20 image 7d8527b4…; bss −38K/code −5K/reserved −44K
> ×4 = the released model reservation) LANDED 2026-12-19.** The
> F.3 object era is COMPLETE (a–e). **F.6a (clocksource FRAMEWORK:
> rust/kernel/time/clocksource/src/{framework,jiffies,devices}.rs —
> the C registry state machine (rating-ordered enqueue with tie
> order, register_scale/update_freq_scale with the sec clamp +
> max_deferment RE-derivation of max_cycles, watchdog enqueue/
> select, find_best NULL-gate = silent registrations pre-
> finished_booting, __clocksource_select, done_booting's curr =
> default_clock assignment, suspend-select NONSTOP-only), jiffies
> family incl. the PIT refined mult 255961088, hpet/acpi_pm
> statics; payload F6A_CS_REGISTRY — the M-B.9-refined/M-B.24/
> M-B.29/M-B.42-F print sites became registry TRANSITIONS whose
> events render the (byte-identical) lines; refined-jiffies golden
> L83 coverage gap CLOSED from the functional path; M-B.41-F
> Switched-to migration pending the tsc-early leg; +11 framework
> tests workspace 583/0; matrix f6a-a 20/20 image e5996f9e…)
> LANDED 2026-12-19.** **F.6b (the TSC eras: rust/arch/x86/kernel/tsc —
> quick_pit_calibrate FULL protocol LIVE on the matrix VMs (3686.274
> MHz measured vs golden-host 3686.233 — measured-quantity class),
> the Intel CPUID/MSR legs gated, the determine sanity block, golden
> L31-32 era-1 at setup.c:1021 position; the call-graph correction:
> tsc_init runs in x86_late_time_init (time.c:83), NOT device_initcall
> — eras 2+3 at their TRUE C positions between mb29 and mb30; the
> clocksource_register_khz(tsc-early) REAL framework registration
> (golden L127 byte-exact reproduction at golden-host khz lives in
> the crate test — first mask64 sec-600 clamp + overflow-bound
> clocks_calc_max_nsecs exercise); calibrate_delay lpj_fine leg →
> L128; the M-B.41-F Switched-to ratings model RETIRED — now the
> done_booting() transition, line byte-identical; M-B.42-F gate
> list 5/curr/finished; B-F6B-1 sentinel; check_rcu_window window
> 40→42 with the two host-measured lines structurally compared +
> new [17] era-1 pair check (documented migration, nothing
> weakened); crate 10 tests, workspace 593/0, clippy all baselines;
> matrix f6b-a 20/20 image 391e829c…) LANDED 2026-12-19.** **F.6d
> (sched_clock/cyc2ns + real printk timestamps: tsc crate
> SchedClock/Cyc2nsData/mul_u64_u32_shr/__set_cyc2ns_scale/
> INITIAL_JIFFIES +7 tests (17); payload record() ts at vprintk_store
> entry, tsc_enable_sched_clock legs LIVE at era 1, lpj_fine own leg
> at era 2; ts-column contracts — compare_boot [6] pre-enable
> zero-ts BOTH sides + check_rcu_window [18] zero-boundary/monotonic
> per side, golden-validated ×4; B-F6D-1 sentinel with the LIVE-
> probed golden-runner identity (QEMU TCG "TCGTCGTCGTCG", features
> 0 — the first-pass KVM-shaped gate was caught panicking by the
> live boot and corrected from probe evidence); quick-PIT flake
> CLASS documented (golden C 6/10 vs payload 1/10 on this runner;
> versioned tools/tests/run_matrix.sh with the bounded pit-fail
> retry; matrix f6d-a/b kept as trigger records) — final matrix
> f6d-e 20/20 on the tree-identical image 5593f35d…
> (build-record-f6d-final.json; code-identical earlier build
> c7e23d72… passed f6d-c 20/20), evidence docs/evidence/
> f6d-sched-clock-ts-20261219/) LANDED 2026-12-19.** **F.4a-c (the
> buddy OBJECT alloc core + the RUNTIME pcp free chain + the object
> alloc-oracle leg: objalloc.rs — the FULL alloc chain over the real
> page objects (get_page_from_free_area :886, expand :1734,
> rmqueue_smallest :1921, find_suitable_fallback :2292, rmqueue_steal
> :2454, try_to_claim FULL+PARTIAL :2324 + straddle/mobility gates,
> prep_move :2007 + __move_freepages_block :1974 + move_to_free_list
> :832, the pcp-dispatch :3418 leg, rmqueue_buddy/dispatch/rmqueue/
> get_page_from_freelist, gfp_migratetype/gfp_zone; the corpus-seed
> oracle_seed_buddy_block = apply_initial_lists :2663 with the
> COHERENCE CONVENTION pageblock-map := record mt — EMPIRICALLY
> observable-neutral on the six non-MOVABLE I-record scenarios);
> objfree RUNTIME free (free_page = the ___free_pages :5610 entry
> with the REAL PageBuddy double-free guard + the REAL
> free_pages_prepare CHECK_AT_PREP reset + the pcp commit/drain B1
> machine — the object model now OWNS a `pcp: PcpState` — + the
> order>3 direct path; new BuddyObjError variants rendered
> exhaustively by the payload sentinel); +16 host cells
> (buddy_objalloc_tests — unbounded-merge round trip, :3418 halving
> via the full rmqueue dispatch, direct-path bypass, real-LRU clear,
> double-free guard); the NEW third alloc-dump leg
> (buddy_obj_alloc_oracle_dump.rs, 23 scenarios through the OBJECT
> chain, real intrusive dump order + real marks + real P records):
> **DIFF-PASS 260 (C == count) AND OBJ-DIFF-PASS 260 (C == OBJECT)**
> — the count leg stays as the historical triangle witness; buddy
> 148/148, workspace 616/0, clippy baselines; matrix f4-a 20/20
> (image 191a5c1b…) + FINAL matrix f4-b 20/20 (image a42decd0…,
> build-record-f4b.json; flag geometries 4/4/1/1 bounded PIT retries
> — documented flake class) — evidence docs/evidence/
> f4-buddy-obj-runtime-20261219/ + f4c-buddy-obj-alloc-oracle-
> 20261219/) **LANDED 2026-12-19.** **F.4d (the runtime-owner FLIP —
> the MB11_ALLOC_MODEL static RETIRED from the payload: the OBJECT
> model is the SOLE buddy owner. objfree: the :3000-3010 mt clamp,
> the pub free_frozen_pages entry (:2975-3020), the FULL
> free_reserved_pages (the __free_frozen_pages :6556 leg — initrd
> pages now REALLY enter the buddy), pfn_in_buddy (walk
> containment — only the coalesced head carries PageBuddy); the D21
> handoff block + 5 panic/decode helpers deleted (dead_code-
> enumerated); all consumers re-anchored (slub/vmalloc/shrinker libs
> + 7 fixtures, mb12 helpers → REAL walks, keyring dual-bookkeeping
> collapsed to the single real transition with object-state gates);
> meminfo gate contract MIGRATED (ownership-era free==totalram →
> totalram boot-fold identity vs live memblock + nr_free<=totalram +
> NEW Σ-listed==stat; printed nr_free = the object NR_FREE_PAGES
> stat); +6 frozen-free host cells (buddy_objfree_f4d_tests — the
> pcppages_bulk map re-read :1525 pinned: the commit clamp steers
> only the PCP list; memmap-init MOVABLE default :1147); fixture
> corrections: object-seed alignment guard rejected the count-era
> pfn 500 → sheaf LP3 + vmalloc VN3/6/7 re-anchored to 504; gates:
> workspace 623/0, buddy lib clippy 0, payload clippy EXACTLY 8,
> buddy-alloc oracle DIFF-PASS 260 + OBJ-DIFF-PASS 260 with clamps
> live, **slub-init oracle DIFF-PASS 1670 (the REAL kmem_cache_init
> over the OBJECT buddy is C-byte-exact — the F.4 re-earn)**; smoke
> m256: reserved −1428K/available +1428K/bss −1422K = the released
> static (the f3e signature), totalram-fold gate PASSES live; final
> matrix f4-d 20/20 on image 12d2e51168f7… (build-record-f4d.json;
> flag geometries 4/1/2/1 bounded PIT retries) — evidence docs/
> evidence/f4d-runtime-flip-20261219/) **LANDED 2026-12-19.** **The
> F.4 SLUB-integration era is COMPLETE (a–d).** **F.7a (the interrupt
> SUBSTRATE) LANDED 2026-12-19** — NEW crates
> rust/arch/x86/kernel/apic (the full boot-CPU setup_local_APIC state
> machine per apic.c:1509-1642: SPIV soft-disable → flat LDR/DFR →
> TASKPRI 0x10 → clear_ISR with EOI-per-bit → SPIV enable|SPURIOUS →
> LVT0 ExtINT branch → LVT1 NMI branch (apic_extnmi == BSP default →
> UNMASKED on the BSP), apicdef constants, the ApicAccess seam) +
> rust/arch/x86/kernel/idt (gate_struct/idt_ptr/pack_gate per
> desc_defs.h + desc.h, __KERNEL_CS = 0x10) + the REAL 256-gate IDT
> install at rust_main top (two honest-intermediate linked stubs: the
> exception range cli/hlt-halts, the device range completes and
> `iretq`s; DPL0 interrupt gates, IST 0 — the upstream trap/IST/per-
> vector dispatch is the RECORDED F.7c/F.8 upgrade contract; `sti`
> still NEVER executed) + THE FIRST REAL MMIO IN THE PAYLOAD (the
> MADT-decoded LAPIC page over the identity-mapped boot PD; the
> WB-vs-upstream-UC-fixmap deviation recorded). Position =
> apic_bsp_setup's own (apic.c:2347 — between the two existing APIC
> lines, both still byte-identical). VERIFICATION = STATE GATES with
> ZERO new log lines: SIDT limit+base + all-256-gate present/segment/
> target/IST assertions + LIVE LAPIC readbacks (SVR ENABLED|0xff,
> TASKPRI 0x10, LDR 1<<cpu, LVT0/LVT1 exact); a stale ISR/IRR map is
> an explicit B-F7A-1 out-of-model detection. Host 637/0 (+8 apic
> golden-sequence/branch/EOI/FOCUS/LVR cells, +6 idt encoding cells
> incl. the golden 16-byte LE gate image); new-crate clippy 0, payload
> clippy EXACTLY the 8-baseline; image 7e116c06d884…
> (dist/build-record-f7a.json); smoke m256 0 sentinels with the
> readback gates passing LIVE, figures moved ONLY by the substrate
> footprint (code +4K, bss +4K = the IDT table, reserved +8K /
> available −8K), all four flag-checkers rc=0; ELF stub bytes verified
> (`48 cf` = iretq); evidence docs/evidence/
> f7a-irq-substrate-20261219/ (matrix f7-a 20/20, flag geometries
> 1/3/2/5 bounded PIT retries). **The ..TIMER `vector=0x30` is now
> DERIVED, not assumed** — vector_configure_legacy assigns
> ISA_IRQ_VECTOR(0) = 0x30 (ISA_IRQ_VECTOR = 0x30+irq) DIRECTLY to
> IRQ0 at descriptor allocation, and lapic_assign_system_vectors
> pre-assigns the 0x30..0x3f matrix bits with the 0x32 cascade
> SYSTEM-marked; dynamic device allocations take lowest-free from
> 0x20 (docs/design/interrupt-subsystem-notes.md §F.7b). **F.7b-PARTIAL
> (the irq_matrix PORT + whole-file C differential) LANDED 2026-12-19**:
> NEW crates rust/lib/bitmap (generic bitmap/cpumask mirror —
> __bitmap_or/andnot/set, BITMAP_LAST_WORD_MASK, the bounded
> find.h searches; the semantics cells caught a real lib bug the
> corpus could not reach: upstream's `-(nbits)` is the ARITHMETIC
> negation, `!nbits == -nbits-1`) + rust/kernel/irq/matrix (in-place
> const-generic `IrqMatrix<CPUS, WORDS>`, per-site latched
> `warn_on_once!` seam, u32 counters wrapping exactly like upstream's
> `unsigned int`); harness tools/oracle/irq-matrix compiles the FROZEN
> matrix.c as ONE TU against a host shim (README fidelity table,
> provenance.json; the boot-replay corpus is DERIVED from idt.c +
> irq_vectors.h + trapnr.h under the reference .config — 32 system
> vectors, no constants) and replays the 126-op corpus on both sides:
> **run.sh DIFF-PASS — 280 dump lines BYTE-IDENTICAL C vs Rust, x8
> repeats each side**, WARN stderr multiset pinned to
> expected-warns.txt (the assign :332×2/:334 + free :429×2/:432
> reject legs = 4 distinct sites, asserted per-site-BY-NAME in the
> port's own differential test; empty-mask -EINVAL + -ENOSPC legs now
> compared too); 24 new host cells (11 bitmap + 12 matrix semantics +
> 1 corpus differential) → workspace **661/0**; new-crate clippy 0,
> new files fmt-clean. The F.7a tree fa57ae2 verified STANDALONE
> 637/0 in an isolated worktree. **F.7b-LIVE (the IOAPIC probe + LIVE
> vector-matrix replay + the ..TIMER RE-EARN) LANDED 2026-12-19**:
> the apic crate's NEW ioapic module (mp_register_ioapic with the
> MMIO-window VER decode, the legacy-10-byte MADT override layout
> bus@2/source_irq@3/gsi u32@4/flags u16@8 pinned from LIVE raw bytes
> — actbl2.h:1336-1342; the probe's golden-shape gate caught a
> real decode bug FAIL-LOUD on the first live boot, evidence
> archived), the NEW rust/arch/x86/kernel/i8259 crate
> (mask_8259A_irq + init_8259A + the byte-view cached masks — the
> golden-ACPI-boot subset, enable/unmask/mask_and_ack tracked F.7c+),
> the idt crate's system-vector table data feeding
> `f7b_matrix_boot_assign` as the SINGLE source (32 assign_system +
> cascade + online + 15 legacy assigns, state gates
> systembits_inalloc=2/allocated=15/available=186 + AMAP
> 0xFFFB000000000000 = the boot_replay_geometry cell's corpus-pinned
> figures), the LIVE gsi_top into the mb24 nr_irqs derivation
> (B-24-4 constant retired), the 15 setup_IO_APIC-era
> irq_matrix_reserve transitions (cascade -EINVAL skipped, pins from
> the LIVE mp_irqs decode), enable_IO_APIC (ExtINT scan,
> ioapic_i8259={-1,-1} gate, clear_IO_APIC + 24-pin RTE read-back),
> end_local_APIC_setup=lapic_setup_esr (ESR/LVTERR read-back) and the
> check_timer prologue LIVE (mask(0), LVT0 ExtINT rewrite, init(1)
> with IMR read-back, PIT-derived udelay, live find_isa_irq_pin/apic,
> vector cross-gated against the live alloc map) — the ..TIMER line's
> EVERY field now derives from live state and the announce constants
> are RETIRED. +20 host cells (12 ioapic + 4 i8259 + 3 idt + 1
> boot-geometry) → workspace **681/0**; lib-crate clippy 0, payload
> binary EXACTLY the 8-baseline; image 52a49c9c7ec5…
> (dist/build-record-f7b-live.json); **matrix f7b-live 20/20**
> (flag geometries 1/2/2/1 bounded PIT retries) — evidence docs/
> evidence/f7b-live-20261219/. Recorded deferrals (F.7b-live-2): the
> irq_domain object machinery (mp_irqdomain_create/setup_ioapic_ids/
> sync_Arb_IDs/setup_IO_APIC_irqs/init_IO_APIC_traps). The F.7b-era
> corpus-pinned reserve model was later RETIRED by the era-2
> experiment below — the domain legs themselves remain the tracked
> payload obligation). **F.7c-LIVE (the FIRST LIVE
> interrupts) LANDED 2026-12-19**: the payload runs REAL hardware
> interrupts from check_timer onward — LIVE `hpet_enable` over the
> runtime ACPI HPET table + MMIO (freq/ID/channels/cfg all LIVE: the
> QEMU capability-period stand-in RETIRED, the golden hpet
> `max_idle_ns: 19112604467` re-earns the 100 MHz derivation) + the
> legacy-route `HPET_CFG` leg with read-back + ch0
> clockevents_config_and_register (mult 429496730/shift 32, deltas
> 1920/21474836451 ns, the FULL periodic program 100000 cycles =
> 1 ms @ 100 MHz both-CMP + counter restart) + the REAL
> `tick_handle_periodic` binding + `global_clock_event` (check_timer's
> top gate now a live state check); `setup_default_timer_irq` over
> the NEW rust/kernel/irq/core crate (fresh-action startup against the
> REAL `no_irq_chip` noop_ret, check_irq_resend fresh-!PENDING 0,
> IRQS_STARTED/ACTIVATED gates); the mp_irqdomain_alloc CHIP slice at
> the pre-check_timer position (MpChipData attr/preconfigure/
> irq_2_pin + ioapic_chip/handle_edge_irq); the check_timer POST-
> PRINT cycle — edge pin (level-unmask arm correctly NOT taken),
> `mp_irqdomain_deactivate` + RTE masked read-back,
> `vector_irq[0x30]=desc0`, `setup_msg_routing` +
> `mp_irqdomain_activate` + field-by-field RTE read-back, and
> `timer_irq_works`: the boot slice's FIRST `sti`, TSC-capped pause,
> the `time_after(JIFFIES_64, t1+4)` RECEIPT on the real counter
> consumed through the live pipeline + STRICTLY-GREW state gate, out:
> `sti` + rflags.IF read-back; the IDT device/spurious ranges moved to
> REAL packed per-vector stubs (`f7c_irq_entries_start` 8-byte stride
> + `f7c_spurious_entries_start`, pt_regs 15-push + vector-in-ORIG_RAX
> glue, `f7a_idt_ret` retired, per-range gate verification via
> `f7c_gate_target`); jiffies_64 MIGRATED to the new
> rust/kernel/time/timer crate (F6D static retired). NEW crates also:
> clockevents/tick/softirq/x86-hpet/x86-time/x86-irq (+ioapic
> modify_irq/sync/data_read extensions). ..TIMER..tsc-early adjacency
> re-earned with ZERO new lines; later windows run IF=1 under live
> ticks byte-identically. All new-crate clippy 0, payload clippy
> EXACTLY the 8-baseline (two
> transient new sites fixed at source, not budgeted); image
> 976e735aaa25… (dist/build-record-f7c.json; a pre-fmt 5142d1aa…
> build passed the identical suite — both runs archived);
> **matrix f7c-live-b
> 20/20** (flag geometries 2/2/1/1 bounded PIT retries, all flakes
> archived) — evidence docs/evidence/f7c-live-20261219/, design
> docs/design/f7c-first-live-irq-notes.md. **F.7b-live-2 ERA-2
> EXPERIMENT + CORPUS RE-ANCHOR LANDED 2026-12-19** (evidence docs/
> evidence/f7b-live2-era2-experiment-20261219/, design note rewritten
> to the proven chain docs/design/f7b-live2-ioapic-irqdomain-notes.md):
> the setup_IO_APIC vector-matrix era was settled by an
> INSTRUMENTED-REFERENCE BOOT (scratch tree copy + FEXPR prints, def-
> config build, RAN-TO-END — not by static reading), resolving the
> make_8259A/BUG_ON paradox. Ground truth: SeaBIOS MP table has
> FIFTEEN mp_INT entries (isa0→gsi2 + identity isa1..isa15, NOT
> five; the README's “SIXTEEN” was a prose typo, corrected in place); io_apic_irqs = ~PIC_IRQS = ~0x4; virq0 arrives ACTIVATED at
> vector_configure_legacy (PINNED 0x30, zero matrix ops); the
> fourteen identity pins each clear_irq_vector-free their legacy
> vector + take one irq_matrix_reserve (vector_assign_managed_shutdown
> sets hw_irq_cfg.vector = 0xEF via apic_update_irq_cfg, zero matrix
> ops, NO vector_irq slot write — the landing corrected the
> chip_data_update attribution in this paragraph);
> init_IO_APIC_traps is a TRUE NO-OP (the !cfg->vector gate is false
> on every pin — zero make_8259A_irq). Dump-point folds {allocated=1,
> available=200, reserved=14, systembits=2, amap=0x0001000000000000}
> reproduced identically by the frozen-C oracle (re-anchored era-2
> corpus, run.sh DIFF-PASS 293 lines ×8) AND the live reference; the
> matrix boot cells (boot_replay_geometry, semantics boot_era + 4
> dependents) re-anchored to those folds. Recorded fidelity follow-up
> (zero fold impact): live system_map word0 carries SYSTEM bits for
> vectors 3/14/20 the idt.c-derived corpus list lacks (below
> alloc_start). FEXPR also pinned the POST-`..TIMER` failed
> assign_vector_locked(virq0) → irq_matrix_alloc -EINVAL (empty mask,
> zero state change) the payload's check_timer post-print legs must
> reproduce. The payload F7B_MATRIX gate re-anchored from {15/15/186}
> to these folds WITH the domain-leg landing below. Tree-wide `cargo fmt --check` drift verified PRE-EXISTING on
> HEAD (800+ hunks in untouched bootparam/e820/tsc/slub/vmalloc/
> main.rs; prior fmt gates were crate-scoped) — sweep at image-record
> time, not mid-unit. Tracked (never faked): the
> ExtINT/virtual-wire fallback LADDER + the dynamic-era mp_irqdomain
> objects (alloc_irq_from_domain gsi path, mp_register_gsi, free/
> remove — the static F.7b-live-2 chain LANDED, see below),
> check_irq_resend actuation, update_wall_time/
> update_process_times/profile_tick, __do_softirq body,
> calc_global_load, spurious pr_emerg legs, IST stacks + 0x00-0x1F
> halt intermediates, pit_timer_init world. +46 host cells this era
> (9 irq-core flow + 8 clockevents + 8 x86-hpet + 7 apic f7c_rte + 3
> x86-time + 3 time-timer + 2 tick + 2 x86-irq + 2 softirq + 2
> i8259-pending → workspace 727/0, the last +1 being this
> session's `modify_irq_mask_unmask_legs` cell). **F.7b-live-2
> DOMAIN LEGS LANDED 2026-12-19** (see the ledger entry below;
> workspace **743/0** = +10 apic `f7b_live2_tests` + 5 irq-core
> flow cells + 1 i8259 unmask cell; image 6193d6dabb32…, matrix
> **f7b-live2 20/20**; evidence docs/evidence/f7b-live2-20261219/):
> the REAL `setup_IO_APIC` irq_domain chain now runs LIVE over the
> live matrix (probe → 15-entry mp_irqs + isa_irq_to_gsi INVALIDation;
> `io_apic_irqs=~0x4`; `mp_irqdomain_create` dynirq_base 24; the
> acpi_ioapic-dead `setup_ioapic_ids` + modern_apic-DEAD
> `sync_Arb_IDs` gates (golden LVR VER 0x14 + AMD family 0xf — the
> “VER 0x10” reading corrected); 15-pin `setup_IO_APIC_irqs` through
> the new `apic::vector` legs with the era-2 folds + traploop +
> vector_irq end-state gates LIVE; the corrected no_irq→XT-PIC→
> IO-APIC chip timeline (init_ISA_irqs pre-bind, REAL PIC unmask at
> timer startup); the check_timer-post `x86_vector_activate` pinned
> pair; `ioapic_initialized=1`; the reserve + CHIP-slice stand-ins
> RETIRED). **F.6c (timekeeping CORE + RTC + tick seam) LANDED
> 2026-12-19** (see the ledger entry below; workspace **767/0** =
> +16 timekeeping + 8 x86-rtc cells; image 0f33611d68a3…, matrix
> **f6c-timekeeping 20/20**; evidence docs/evidence/
> f6c-timekeeping-20261219/): new crate rust/kernel/time/
> timekeeping (tk_core + NTP boot subset — 16 cells), x86-time
> `rtc.rs` (mc146818 chain + mktime64 — 8 cells), the
> tick-common.c:99 `update_wall_time` RECORDED obligation RETIRED
> via the tick-crate callback seam, the L115-window REAL
> timekeeping_init (jiffies bind, live exactness gates) and the
> L258-window REAL change_clocksource rebase onto tsc-early.
> **F.5 (initcall engine + PREL32 linker table) LANDED 2026-12-19**
> (see the ledger entry below; workspace **777/0** = +10 init cells;
> image cb0bff388c94…, matrix **f5-initcall 20/20**; evidence
> docs/evidence/f5-initcall-20261219/): new crate rust/kernel/init
> (do_one_initcall/do_initcall_level/do_initcalls/do_pre_smp_initcalls
> + blacklist legs); link.ld INIT_CALLS mirror; the L258 window body
> IS now the registered `.initcall5.init` clocksource_done_booting
> fs_initcall — its SwitchedTo print comes out of the engine walk
> with live cell-encoding/endstate gates.**
> **F.5b (hpet_late_init table registration) LANDED 2026-12-19**
> (see the ledger entry below; image 61ab8e974107…, matrix
> **f5b-hpet 20/20**; evidence docs/evidence/f5b-hpet-20261219/):
> the fs span now holds TWO gate-pinned cells in reference order —
> hpet_late_init (L255-L257 print inside the walk, LIVE HPET facts +
> CFG re-enable leg) then clocksource_done_booting (L258).**
> **F.8a (kobject/kset core: crate rust/lib/kobject — full
> lib/kobject.c lifecycle + uevent state-flag legs, 17 host cells;
> payload ksysfs_init runs the REAL kobject_create_and_add("kernel",
> NULL) at the do_basic_setup position with the kernel_kobj endstate
> gate; kernfs-nodes/netlink-send sysfs containment RECORDED in
> docs/design/f8-kobject-base-notes.md §4+§6; image
> 48912ac376b4…, matrix **f8a-kobject 20/20**; evidence
> docs/evidence/f8a-kobject-20261219/) LANDED 2026-12-19.**
> **F.8b-i (driver-model registry: crate rust/drivers-base — the
> kset/kobject-level driver_init members devices/buses/classes/
> firmware/hypervisor/swnode with the 11-object/5-kset registry gate
> at the init/main.c:1470 position; image d67a8d5232db…, matrix
> **f8b-base 20/20**; evidence docs/evidence/f8b-driver-init-
> 20261219/) LANDED 2026-12-19.**
> **F.8b-ii/iii (device/driver core + platform/faux/auxiliary at
> their exact init.c:35-38 slots: model/devcore/bus/class/drv/dd/
> platform/faux/auxiliary modules + kobject extensions, 14 new host
> cells, payload gates 23-objs/14-ksets + the device-core endstate
> gate set, print-ring gate) LANDED 2026-12-19. Verification path:
> first matrix f8b-probe 16/20 FAIL -> boot-stack-overflow REGRESSION
> root-caused (gdb watermark 12304/16384 = 75% at the first tick;
> GLOBAL_CLOCK_EVENT clobbered -> #GP storm; all 4 flag boots hung)
> + fixed (#[inline(never)] on the f8b/f8a/f5 era fns + boot_stack
> 16->32 KiB RECORDED DEVIATION for the unified payload stack;
> post-fix watermark 12176/32768 = 37% at first tick); then a
> live-evidence gate fix (per-bus drivers-kset refcount: faux = 3 —
> faux_driver's priv kobject takes the kset-as-parent + kobj_kset_join
> pair per faux.c:247 + bus.c:776-779 + kobject.c:227-233; the LIVE
> state was correct, the gate expected 1). Matrix f8b-stack **20/20
> DIFF-PASS** on image 93e59033… (milestone f8b4). Evidence
> docs/evidence/f8b-probe-20261219/ (regression record incl. raw
> matrix-f8b-probe + matrix-f8b-stack artifacts). KNOWN HARNESS
> WEAKNESS (recorded, strengthening is a pre-f8c decision):
> run_matrix.sh boot_model = "not pit-fail" so HUNG boots
> mis-label as reached-model; cmp verdicts remain the real gate.**
> **F.8c (the /sys/devices/system subsystems: subsys_system_register
> + memory/node/cpu/container at the init.c:39-42 slots) LANDED
> 2026-12-19: base crate rust/drivers/base {subsys,memory,nodedev,
> cpudev,container}.rs + model/devcore extensions (BusType.dev_name,
> DeviceRec id/offline/offline_disabled, BusRec.dev_root,
> memories/node_devices/cpus tables, sections_per_block, %s%u
> dev_name leg, get_device_parent dev_root branch, print kinds
> 12-19); system_tests 10/10, drivers-base 30/30; payload init
> calls over LIVE boot state (MB11 sparse walk, MB5C_MEMORY,
> acpi_topology pin, F.3 PopulatedZone) + full endstate gate set.
> THREE gate-expectation fixes found by boot (base crate correct
> throughout): per-bus drivers-kset refcounts (faux 3), system
> root-device refs 1+nmembers, PHYSICAL memory block ids at the
> 4 GiB hole (matrix f8c 19/20 -> flag4096 member-name halt ->
> memory.c:172/:806). Matrix **f8c2 20/20 DIFF-PASS** on image
> 22e7479d… (milestone f8c3). Evidence
> docs/evidence/f8c-system-20261219/ (incl. the f8c regression
> record). HARNESS TASK DONE (67edc5b: boot_model now requires
> the FERRINUX-MB5A completion sentinel — hung boots can no
> longer mis-label reached-model). F.9 DESIGN DONE (3cb907a:
> docs/design/f9-pci-notes.md producer anchor map + object model
> + F.9a/b/c decomposition). **F.9a — resource core — LANDED
> 2026-12-19: rust/kernel/resource (workspace member); the
> kernel/resource.c tree machine (request/insert/release,
> __insert_resource descent/absorb/partial-bad, request_region
> busy-marker + window-descent, release_region descend-past-
> container) transcribed leg-by-line with pinned citations;
> 17 host differential cells, crate clippy 0 all-targets, fmt
> clean, workspace 841/0. No boot surface yet (F.9b consumes
> it); evidence docs/evidence/f9a-resource-20261219/.** F.9
> split by design: F.9b-1 access layer / F.9b-2 objects+scan /
> F.9c ACPI-leg (f9-pci-notes §4 REVISED 2026-12-19: golden
> interleave VERIFIED — quirks #14/#16 + ext-tags #15 fire
> per-device inside pci_device_add, so F.9b-2 covers #8-#16 as
> one unit). **F.9b-1 — PCI access layer — LANDED 2026-12-19**
> (crate 9a5dc2d + payload wiring): rust/drivers/pci conf1/conf2
> raw ops + guards, sanity/type1/type2 checks, direct_probe with
> REAL request_region on the LIVE ioport_resource (F.9a tree
> roots ioport/iomem created in the mb35 window), ECAM sorted
> table/parse/valid-entry/reserved-shrink/reject/arch-init chain,
> pci_arch_init (init.c:11-47) + pcbios $PCI-scan leg; payload
> renders golden #1-#3 from the crate print ring (the 3-print
> ring-shape gate REPLACED the old year>=2016 panic; $PCI scan +
> nent bounds panic-gate out-of-model legs; e820 predicate mirrors
> __e820__mapped_all e820.c:111-143); end-state gates assert ops
> selectors/port_cf9_safe/pcibios_last_bus/region-vs-live-MCFG/
> ioport conf1 child/event bits. Matrix **f9b1 20/20** on image
> 54b866cc…; 14 crate differential cells; payload clippy exactly
> 8 baseline sites; workspace 855/0. Evidence
> docs/evidence/f9b1-access-20261219/. §5 open questions
> Q2/Q3/Q5/Q6 RESOLVED (f9-pci-notes §7). **F.9b-2 — pci objects
> + scan — LANDED 2026-12-19** (crate 8255ce1 + payload wiring):
> golden #8-#16 re-earned from the LIVE pci_create_root_bus /
> scan / survey family (mb36f/mb37f announce models retired; #8-
> #9 + the 20 scan lines render from the crate print ring;
> pcibus_class/pci_driver as REAL .initcall2.init cells with the
> postcore walk split 0..=3 / 4..=7 and LIVE bus_is_registered/
> class_to_subsys gates; f8a/f8b moved to the do_basic_setup
> position init/main.c:1466-1475). THE PER-SIZE _CRS CONTRACT
> (found by the first f9b2 matrix 17/20 — notes §10): the q35
> windows are memory-size dependent (32-bit hole start = RAM top;
> 64-bit hole = fixed 32GiB sliding); gates derive them from live
> invariants and ALL FOUR -m sizes render their own goldens'
> 31-line PCI region byte-exactly — strictly stronger than the
> announcement model. Live fact: QEMU e1000 MASKS the DEVCTL
> EXT_TAG write (belief-state pin, notes §8). Matrix **f9b2b
> 20/20** on image 38569bae…; 9 crate differential cells; payload
> clippy exactly 8 baseline sites; workspace 864/0. Evidence
> docs/evidence/f9b2-scan-20261219/. **F.9c-1 — AML `_OSC`
> evaluator + platform/host-bridge negotiation + OSC_OWNER —
> LANDED 2026-12-19** (crate 7945c2a + payload half): exec.rs
> scoped AML interpreter over the LIVE namespace + osc.rs
> bus.c/pci_root.c legs; golden L177/L185-L187/L196 render from
> the LIVE `\_SB_.PCI0._OSC` execution (AND-mask grant 0x14, LTR
> missing), L181/L182 from the MB36F_USE_CRS/USE_E820 mirrors,
> #10 from the OSC_OWNER clear-only decode into real
> pci_host_bridge native_* bits; check_rcu_window [5] contract
> MIGRATED 16→21 anchored lines (the f9c1 matrix's 4 failures WERE
> that model shift, zero behavioral mismatches — every other check
> green; f9c1b re-earned 20/20); image e2ad1929…; 11 host cells;
> evidence docs/evidence/f9c1-osc-20261219/. **F.9c-2 — ACPI
> pci_link objects (#17) — LANDED 2026-12-19** (crate 5d31e79 +
> payload half): link.rs pci_link.c object mirror over the LIVE
> parsed DSDT (the check_possible hole-quirk + intra-add() order via
> add_prepare/render/add_finish), exec.rs extended (NameString
> calls, frame-local buffers, CreateDWordField, Field R/W via
> PirqCfgOps=conf1), IQST/IQCR executed LIVE (IRQs + _DIS bit7
> read-back are VM facts), 16-link host census = golden L217-L232;
> THE WHOLE mb38f ad-hoc evaluator (~700 lines) retired. Matrix
> **f9c2 20/20** image 2b020d66…; evidence
> docs/evidence/f9c2-links-20261219/. **F.9c-3 — vgaarb objects
> (#18) — LANDED 2026-12-19** (crate a5ee6d6:
> rust/drivers/pci/src/vgaarb.rs + 8 cells, clippy 0; payload half,
> this commit): golden #18 (L251-L254) re-earned from the LIVE
> object machine over the MB.37-F enumerated table (pci_is_vga
> filter, LIVE conf1 PCI_COMMAND owns, boot-device legs with
> explicit OutOfModel, root-bus NULL-bridge sharing semantics,
> zeropage framebuffer ⇒ firmware-default sentinel), endstate gates
> incl. FRESH PCI_COMMAND re-read; the old mb40f ad-hoc window
> DELETED. Matrix **f9c3 20/20** image be434b43…; evidence
> docs/evidence/f9c3-vgaarb-20261219/. **F.10a — scan device
> objects + pnpacpi (golden #19) — LANDED 2026-12-19** (crate
> 62195fd + payload half, this commit): acpi-parse devices.rs
> (namespace DFS, Method _STA via the interpreter incl. HPET
> SystemMemory VEND/PRD_), pnpids 251-id table, walk_pnp_crs +
> IrqOverridePolicy (payload backs it with the LIVE mp/ioapic/
> INT_SRC_OVR/Zen model), exec SystemMemory + 6 operators, aml
> scope-node identity (279→267 pinned); new drivers/pnp crate
> (PnpDev/PnpBus/pnpacpi_add_devices, in-walk IRQ-warn sink);
> payload golden #19 (L259-L262) re-earned from the machine — leg1
> claims from scan objects, leg2 from pnpacpi_add_devices, pnp
> registry PERSISTS for the level-6 serial probe (its ad-hoc replay
> + ≈620 lines of mb42f helpers DELETED). 7 host cells (35-row
> census, found-4 + IRQ-4 warn, VEND=0 negative leg). Matrix
> **f10a 20/20** image 5a212600…; evidence
> docs/evidence/f10a-pnpacpi-20261219/. **F.10b — fixed power-button
> pair (golden #20, L300-L301) — LANDED 2026-12-19** (this commit;
> design docs/design/f10b-button-input.md): the mb46f button
> SYNTHESIS block is DELETED — golden L300/L301 are now re-earned
> from the real chain: acpi_bus_scan_fixed objects (acpi-parse
> devices::add_fixed_device + shared HidCounters, PWRF/SLPF), input
> core (NEW rust/drivers/input: class_register/input_no/
> input_register_device over the base device core + the :2440
> event), NEW rust/drivers/acpi/button (acpi_button_probe
> button.c:672-768: match table via base-crate DriverType.acpi_ids +
> platform_match :1450 acpi-driver leg + DeviceRec.acpi_hid
> companion; fixed-event install into ACPICA's
> fixed_events::FixedEventTable; LID/control-method legs = explicit
> out-of-model errors), and the REAL acpi_default_enumeration loop
> in the mb42f window (scan-handler/pnp/system-dev/forbidden/_DEP/
> backlight gates, walk_pnp_crs decode gate with second-override
> sentinel, 5 real platform devices PNP0A08/QEMU0002/PNP0B00/
> PNP0103/LNXPWRBN with companion; MB42F_SCANSET persists). FADT
> `flags` OFFSET CORRECTION landed with it: 0x70/112 (not 116 — the
> M-B.46-F "0x801" was the reset_register head), live 0x84A5 =
> POWER bit4 CLEAR / SLEEP bit5 SET, QEMU-q35-validated; PROGRESS
> :4234 historical record corrected in place. 4 button cells + 3
> acpi-parse cells + base platform-match cell. Matrix **f10b
> 20/20** image d15bb69d…; evidence
> docs/evidence/f10b-button-input-20261219/ (incl. reg/flag capture
> family note). NEXT: **F.10 remainder per inventory 08 — SCI/PM1
> event RUNTIME (acpi_ev_* dispatch, GPEs, the PM1 enable-register
> write), tables lifecycle, processor, acpi glue (acpi_bus_type/
> LNXSYSTM:00), pdevinfo resource attachment — and F.11 (tty+8250
> re-earn: the pnp *driver* match + the input serio keyboard/mouse
> pair L342/L348)** per inventory 08. HYGIENE DEBT (recorded, not a
> gate): workspace-wide `cargo fmt --check` under rustfmt 1.10.0 is
> dirty on ~30 UNTOUCHED crates (pre-existing at HEAD: e820,
> bootparam, hpet, tsc, printk, rcu, clocksource, tick, slub,
> vmalloc, xarray, rbtree, llist, memblock, page_alloc, percpu,
> decompress…; formatted in earlier eras under older rustfmt
> rules).
> Per-crate fmt gates on touched code REMAIN mandatory; a bulk
> normalization is a separate verified hygiene unit, never mixed
> into functional commits.** The
> historical M-B golden-window log below is the
> compatibility surface built so far, not a completion measure (see
> docs/inventory/07 + 08 for honest functional classification).

- **Phase**: 2 in progress. Phase 0 (bootstrap/provenance/inventory) and
  Phase 1 core (reference build + golden capture + harness validation) are
  **done**. Phase 2: **M-B.1 (x86_64 boot slice) ACHIEVED 2026-12-17**;
  **M-B.2 (zeropage consumption depth + golden-comparison tooling)
  ACHIEVED 2026-12-17 — first DIFF-PASS**; **M-B.3 (early output protocol
  parity) ACHIEVED 2026-12-17 — strict DIFF-PASS**: the payload emits the
  baseline early-boot console protocol (banner / Command line / RAM map /
  BIOS-e820 records with `[    0.000000] ` prefixes + CRLF), compared
  byte-exactly against the golden (all 14 e820 protocol lines identical,
  conditions 7/7). Two defects found and fixed inside M-B.3 (payload
  CR-only record terminators; tool masking chain + firmware-join
  asymmetry). **M-B.4 (compression decision) RECORDED 2026-12-17**:
  in-tree pure-Rust gzip/DEFLATE decompressor (`rust/decompress-gz`)
  implemented + 15/15 host tests incl. the baseline-payload differential
  (45,580,128 bytes byte-exact); boot integration deferred to the image
  milestone after M-B.5 (deviation explicit). **M-B.5 design note
  WRITTEN 2026-12-17** (`docs/design/x86-memory-slice.md`): baseline
  dependency analysis with line-verified citations; sub-units M-B.5a
  (e820 processing) / M-B.5b (sentinel sanitize rebuild) / M-B.5c
  (reservation model + Memory: accounting) / M-B.5d (IDT bridge decision
  record). **M-B.5a ACHIEVED 2026-12-17 (DIFF-PASS x2 legs)**: e820
  processing crate rust/e820 + payload integration; C-oracle
  differential 842 lines / 37 scenarios identical; boot DIFF-PASS at
  -m 512/2048/4096. **M-B.5b ACHIEVED 2026-12-17 (DIFF-PASS x2 legs)**:
  rust/bootparam sanitize_boot_params rebuild (real-header oracle,
  12 dump lines identical; oracle caught + we fixed an eddbuf
  preserve-length defect 216->492); fail-loud sentinel check retired
  (tracked deviation #1 RESOLVED); boot DIFF-PASS maintained.
  **M-B.5c ACHIEVED 2026-12-17 (regression gate DIFF-PASS + content
  legs DIFF-PASS x4)**: rust/memblock region model + e820 trim
  primitives + gated `RAMDISK:`/`Memory:` emission (ferrinux.meminfo);
  design §5.3 variation matrix COMPLETE (256/512/2048/4096); ELF
  geometry audit — all emitted section figures genuine.
  **M-B.5c addendum 2026-12-17: trim primitives C-oracle leg LANDED**
  (tools/oracle/e820/ extension — DIFF-PASS, 928 dump lines / 53
  scenarios; no kernel code changed). **M-B.6a (image milestone design
  note) WRITTEN 2026-12-17** (`docs/design/x86-compressed-boot.md`):
  baseline compressed-boot analysis line-verified (piggy format, gzip
  rule, decompressor flow, extract_kernel/decompress_kernel/
  handle_relocations/choose_random_location, INIT_SIZE formula
  arithmetic-verified vs the reference build, reference header decode);
  slice decisions D1-D12 + 12-item deviation ledger recorded.
  **M-B.6b ACHIEVED 2026-12-17 (smoke-verified)**: decompressor stub
  crate + piggy generation + payload relink + xtask compressed layout
  (default) — uncompressed regression smoke strict DIFF-PASS;
  compressed smoke strict DIFF-PASS + stub silence; compressed flagged
  content DIFF-PASS; image-level round-trip byte-exact per build.
  **M-B.6c ACHIEVED 2026-12-17 (formal verification, DIFF-PASS ×5
  boots)**: image `e10d0a53…6ac0` (record build-record-mb6c.json);
  strict protocol compare under golden conditions DIFF-PASS
  (conditions 7/7, e820 9/9 + gaps 5/5, all 14 protocol lines
  byte-exact, stub silence proven); gated content parity DIFF-PASS
  ×4 configs (totals == e820-derived physpages both sides; av+res==
  total invariant holds); evidence + goldens + docs + status-map
  updated; close-out meta-naming defect found + corrected (recorded).
  **M-B.7 DONE 2026-12-17 (initrd relocate branch, a+b+c close-out)**:
  M-B.7a design §3.6 + allocation primitives (21 tests); M-B.7b
  payload hard-path integration (relocate branch +
  panic_model_no_ramdisk_room fail-loud marker) — boot regression
  easy-path DIFF-PASS x2 (ferrinux-mb7b-reg strict +
  ferrinux-mb7b-flag-2048 content; zero relocate/panic lines — hard
  path boot-unreachable under the fixed harness, decision 7); M-B.7c
  C-oracle differential (tools/oracle/initrd-relocate/: 34 frozen
  fragments from setup.c+memblock.c+memblock.h+init.c, 18-scenario
  corpus, DIFF-PASS 159 dump lines) — CAUGHT + FIXED a real defect
  (RegionList::remove single-pass clobber-on-split -> faithful
  two-phase port of memblock_isolate_range/remove_region +
  remove_split_clobber_regression test; remove now Result; crate 41
  tests, workspace 80 green). Evidence
  docs/evidence/mb7-initrd-relocate-20261217/.
  **M-B.8 DONE 2026-12-17 (the four setup.c reservation flows)**:
  design §3.7 (line-verified call graph) + `mb8_probe` instrument
  (ferrinux.probe-gated) probe-verified the QEMU gating facts (setup_data
  head 0; subarch 0 = X86_SUBARCH_PC → bios gate OPEN; bios_kb 639 +
  ebda_seg 0x9FC0 → reserve [0x9F000,0x100000) = 97 pages = the golden
  zone-DMA unavailable span — cross-validation; PCI 0:2.0 = default NIC
  8086:10d3 ∉ snb_ids → snb gate FALSE) + payload implementation
  (D1-D4: setup_data full walk / bios verbatim / snb gate + bad_pages /
  brk recorded no-op). Boot evidence: reg strict DIFF-PASS (zero
  emission) + flag-2048 content DIFF-PASS; Memory: figures moved only
  via image growth (§3.4 class; the BIOS reservation adds 0 pages to
  reserved∩memory — verified). Evidence
  docs/evidence/mb8-reservation-flows-20261217/.
  **M-B.8 addendum DONE 2026-12-17 (C-oracle leg)**:
  tools/oracle/reservation-flows/ — 16 frozen fragments (setup.c flows
  + ebda.c + bios_ebda.h + platform-quirks.c + the memblock
  reserved-list engine), 20-scenario shared corpus (QEMU-actual
  composition + bios clamp/pull-down/boundary/gate variations + snb
  gate open/closed + setup_data single/chain/INDIRECT + combined +
  brk no-op + overlap-merge), every scenario hand-derived first;
  DIFF-PASS 102 dump lines; no kernel code changed. Runner filter
  hardening: both run.sh use --test target filters (the two dump tests
  share a name — a name filter would clobber the shared dump path).
  **M-B.9a DONE 2026-12-17 (zone/memmap unit — design analysis)**:
  design §3.8 — frozen call chain + emission formats + computation
  model (max_pfn/max_low_pfn derivation, zone limits, span loop, node
  ranges, memmap walk with persistent hole_pfn, SECTION-granular
  validity via for_each_valid_pfn, region-nid NUMA flow); the m4096
  trap resolved (section walk counts 33, not 524321 — raw-length
  reading falsified by golden); ALL FOUR config goldens fully
  hand-derived (last_pfn prints, zone ranges, Initmem, DMA 1/97 +
  DMA32/Normal 33 attribution, NUMA fake-node lines); decisions
  D6-D10 (gating/positions; NUMA prints included + NODE_DATA
  unmodeled; zonelists deferred; recorded unmodeled list;
  MAX_ARCH_PFN hardware-derived).
  **M-B.9b DONE 2026-12-17 (payload + boot verification)**: mb9
  emission unit implemented (e820_end_ram_pfn walk + zone model +
  section-validity counter + NUMA fallback prints; new ConsoleOut
  formatters hash018llx/hashlx/str_pad8); NEW tool check_zonemap.py
  (last_pfn/NUMA/zone-block byte-exact comparison). Boot matrix 8/8
  RAN-TO-END: reg ×4 strict DIFF-PASS + zero-emission gate; flag ×4
  zonemap DIFF-PASS (m4096 trap reproduces: Normal:33 attribution +
  two last_pfn prints) + meminfo DIFF-PASS ×4. Memory: figures moved
  only via image growth (§3.4 class; reserved 152K→164K). Evidence
  docs/evidence/mb9-zone-memmap-20261217/. **M-B.9c DONE 2026-12-17
  (C-oracle differential)**: tools/oracle/zone-memmap — 22 frozen
  fragments (sha256 provenance + IS_ENABLED=1 simplification assertion)
  + 10-scenario shared corpus (every scenario hand-derived FIRST) vs
  the Rust mirror rust/memblock/tests/zone_memmap_oracle_dump.rs:
  **DIFF-PASS 198 dump lines, 10/10 scenarios** on the first full
  pipeline run; first-pass hand-derivation slips (S1-S4 DMA
  region-2 overlap; S8 node start 0x100) caught by the cross-check,
  derivations corrected with slip record. Post-commit sanity
  (citation-fix image c5a96425…01cbf): reg strict DIFF-PASS + 0
  emission; flag-2048 meminfo + zonemap DIFF-PASS. **PHASE 3.1 (boot/
  memory slice) COMPLETE** — remaining slice items (M-B.5d IDT bridge,
  D8 zonelists cluster) are Phase 3.2.
  **M-B.10a DONE 2026-12-17 (zonelist emission unit — design analysis,
  Phase 3.2 first unit)**: design §3.9 — the mm_core_init window's four
  golden prints (Fallback order / Built zonelists + Total pages /
  Policy zone / mem auto-init) fully hand-derived from the frozen chain
  (build_all_zonelists page_alloc.c:6177-6208; vm_total_pages = Σ
  present_pages — managed=present at free_area_init, watermarks 0 at
  zonelist-build time because init_per_zone_wmark_min is a
  postcore_initcall + pgdat double-zeroed; node_order=[0] single-node
  invariant; policy_zone via check_highest_zone; mobility gate 512×4 =
  2048); ALL FOUR golden Total-pages values reproduce exactly from the
  M-B.9c corpus Z records (65405/130941/524157/1048445); decisions
  D11-D15. **M-B.10b DONE 2026-12-17 (payload + boot verification)**:
  mb10_zonelist_cluster (the four mm_core_init-window prints; D12/D13
  gating/positions) + the M-B.9 computation-hoisting refactor
  (Mb9ZoneModel/mb9_zone_model — the spanned/absent/present model is the
  single source for both units). Boot matrix 8/8 RAN-TO-END: reg ×4
  strict DIFF-PASS + 0 emission; flag ×4 check_zonemap (extended with
  the [4] zonelist-window group) + check_meminfo DIFF-PASS. ALL FOUR
  Total-pages values golden-exact (65405/130941/524157/1048445 = Σ
  zone_present; == the golden Memory: totals ×4) + m4096 Policy zone:
  Normal reproduces. Evidence docs/evidence/mb10-zonelist-20261217/.
  **M-B.10c DONE 2026-12-17 (C-oracle)**: tools/oracle/zone-memmap
  extended — 12 new frozen fragments (34 total) + the GFP_ZONE_TABLE
  0xa == ZONE_MOVABLE generator assertion + corpus 12 (S11 tiny-mem
  mobility-off; S12 boundary-2048 strict-`<`) + G guard records (the
  Movable-populated SCENARIO rejected — D9 corruption analysis;
  fragment-level guard, per-scenario policy differentiation):
  **DIFF-PASS 318 dump lines, 12/12 scenarios** — the four golden-
  config windows reproduce the M-B.10b boot evidence EXACTLY at
  oracle level. Corpus-comment corrections: S11/S12 G derivations
  ("G 1 2" → "G 0 2" — ZONE_DMA = 0) + the S1 typo (0x7eddf →
  0x7efdf). **M-B.11a DONE 2026-12-17 (buddy design analysis, design
  §3.10)**: the boot free path mapped end-to-end + the allocation core
  mapped (watermarks-at-boot-0; pcp batch-1 pass-through; fallbacks/
  claim/steal; expand); D16-D20 recorded — including the OPEN page-
  state representation decision (per-pfn table vs interval model) and
  the D18 correction (the Dentry/Inode-cache prints are MEMBLOCK-based
  — future vfs-caches unit, positioned BEFORE the zonelist window).
  The skeleton working-notes file is SUPERSEDED.
  **M-B.11b DONE 2026-12-17 (buddy boot free path — crate + C-oracle +
  payload integration + boot verification)**: D16 RESOLVED — per-
  (zone, order, mt) block COUNTS + conservation invariants (fail-loud)
  + the per-range TRANSIENT POSITIONAL INDEX (RANGE_INDEX_CAP 2048 —
  the cross-range buddy soundness proven: head-block-containment
  argument, oracle README); the full block lists live oracle-side +
  mirror-side via the ListSink event trait (payload: NoopSink; mirror
  test: Vec-tracking sink — single transcription of the merge core).
  C-oracle tools/oracle/buddy-free — 54 frozen fragments (sha256
  provenance + IS_ENABLED assertion vs the reference .config) + the
  8-scenario shared corpus (B1-B8, every scenario hand-derived FIRST;
  the B4/B8 first-pass slips corrected against the oracle authority) +
  the harness zone model = the NODE-CLAMPED span transcription
  (calculate_node_totalpages — corpus-equivalent refactor verified);
  **DIFF-PASS 558 dump lines, 8/8 scenarios** (B/Z/U/F/T records; the
  oracle's internal conservation Σ listed == Σ managed == Σ vmstat == T
  passes per scenario). Rust crate rust/buddy (FreeRangeWalk =
  __next_mem_range lockstep; zone_spans transcription; the frozen free
  chain __free_memory_core → __free_pages_memory → memblock_free_pages
  → __free_pages_core → __free_pages_ok → free_one_page →
  split_large_buddy → __free_one_page merge loop; the pageblock mt
  machinery: memmap-walk init / get_pfnblock_migratetype /
  change_pageblock_range / the mobility gate) + 8 hand-derived unit
  pins + the corpus dump mirror. Payload integration:
  mb11_buddy_free_path (Mb9ZoneModel spans = the single source;
  MB11_BUDDY_MODEL static — the 4 KiB boot stack ruled out stack
  locals; NoopSink; SILENT on success D17; panic_model_buddy_free_fail
  fail-loud sentinel). **Bring-up defect caught by the differential +
  fixed**: the merge loop deleted the buddy but never decremented the
  per-(zone, order, mt) count (B2: observed 3072 != total 2048 — the
  baseline __del_page_from_free_list list_del + nr_free--).
  **BOOT STACK FINDING (pre-existing, fixed)**: the payload's 4 KiB
  boot stack was a DEVIATION (baseline BOOT_STACK_SIZE 0x4000 = 16 KiB
  — boot.h:36-37 CONFIG_X86_64; head_64.S:527-530) AND chronically
  over-committed (measured peak 4424 B pre-M-B.11b — rust_main 2112 +
  mb5c 2312; the excess wrote into the .bss tail below boot_stack,
  latent-benign by layout luck); fixed to 0x4000 (peak 4496 B <<
  16384; the decompress stub's separate 4 KiB stack = M-B.6 territory,
  recorded not changed). Boot matrix 8/8 RAN-TO-END: reg ×4 strict
  DIFF-PASS + zero-emission; flag ×4 meminfo + zonemap DIFF-PASS; the
  model's conservation passes on ALL FOUR real geometries (0 sentinel
  markers — the flag boots execute it; capacity facts: m4096 range-
  index peak ~769 < 2048, pageblock map 2560 < 4096). Memory: figures
  moved only via image growth (bss 71K→83K = +12K stack + model .bss;
  reserved → 220K — §3.4 class). Evidence
  docs/evidence/mb11-buddy-free-20261217/. **M-B.11c-a RECORDED
  2026-12-17 (allocation core design refinement, design §3.10)**: D21
  (the allocation representation — the D16 free-path COUNTS do NOT
  carry allocation; __rmqueue_smallest removes a SPECIFIC head block +
  expand() splits → the allocation model needs the per-(zone, order, mt)
  BLOCK LISTS (the M-B.11b mirror's ListLog representation); HOST-SIDE —
  the payload does NOT run allocation in M-B.11c (the consumer units are
  M-B.11d); the free-path model unchanged; M-B.11d reconciles) + D22
  (the oracle corpus — synthetic allocation sequences: layout-backed
  (B-scenario → boot free path → alloc sequence) + synthetic-list
  (hand-built list state → claim/steal/expand/fallback branches); the
  dump records request→result + post-alloc free state; the conservation
  extends Σ listed + Σ allocated == pre-alloc total) + the boot-time
  reduction (watermarks 0 → the zonelist walk reduces to the first zone
  with a non-NULL rmqueue; pcp batch-1 pass-through; single node;
  migratetype from gfp) + the claim/steal/expand fidelity points
  (expand → HEAD list_add not tail; try_to_claim_block full/partial
  (the 256-page threshold + the page-state count — the hardest
  fidelity point, oracle is the authority); __rmqueue_claim scans DOWN
  (largest), __rmqueue_steal scans UP (smallest)). NEXT: **M-B.11c-b the Rust allocation core** + **M-B.11c-c the
  C-oracle leg** (synthetic sequences → differential); then M-B.11d
  consumer units; the M-B.5d IDT bridge stays deferred to the first
  exception-safe unit.

  **M-B.11c-b/c IMPLEMENTATION PLAN (recorded at the M-B.11c-a boundary
  — the layering resolution + the decomposition, so resumption is
  trivial).** LAYERING (resolves the D21 store question): the
  allocation core is KERNEL LOGIC → it lives in the LIBRARY
  (rust/buddy/src/alloc.rs), no_std + forbid(unsafe_code), with a
  FIXED-CAPACITY block-list store (the BuddyFreeModel fixed-array
  precedent — NOT Vec; generous LIST_CAP, host-allocated via Box in the
  test, fail-loud overflow like RANGE_INDEX_CAP) + a fixed-capacity
  pageblock mt map + (for the partial-claim count) a fixed-capacity
  per-pfn allocated-page state (corpus max_pfn < 0x8000 → 32768
  entries). The HOST bridge (tests/) allocates the model (Box — host
  heap), populates the fixed lists from the free-path ListLog Vec
  output, runs the alloc sequence, dumps. M-B.11d ADAPTS the
  representation for the payload (the interval/free-block model — the
  fixed arrays are corpus-sized, not slice-RAM-sized; the algorithm
  carries over, only the store adapts — not throwaway). DECOMPOSITION
  (build order, each a bounded verifiable piece with hand-derived unit
  pins first — the M-B.11b pins-then-oracle pattern):
    (1) the block-list store + mt map + __rmqueue_smallest + expand +
        page_del_and_expand + get_page_from_free_area (head) + unit
        pins (the smallest-fit/expand core — synthetic list states).
    (2) the fallbacks table (UNMOVABLE→{R,M}, MOVABLE→{R,U},
        RECLAIMABLE→{U,M}) + should_try_claim_block +
        find_suitable_fallback + __rmqueue_steal (block-lists only) +
        unit pins (the steal/fallback branches).
    (3) FULL claim (current_order >= pageblock_order 9: del +
        change_pageblock_range + expand — block-lists + mt map) + unit
        pins.
    (4) PARTIAL claim (< 9: prep_move_freepages_block page-state count
        — the allocated-page tracking + the zone-straddle guard +
        alike_pages + the 256-page threshold + __move_freepages_block +
        set_pageblock_migratetype + __rmqueue_smallest(start_type) —
        THE HARDEST fidelity point; the oracle cross-check is the
        authority) + unit pins.
    (5) the boot-time reductions: get_page_from_freelist zonelist walk
        (watermarks 0 → the first zone with a non-NULL rmqueue; the
        M-B.10 zonelist order per gfp) + rmqueue pcp pass-through (D19)
        + __rmqueue dispatch (NORMAL→CLAIM→STEAL, no NOFRAGMENT/CMA) +
        rmqueue_buddy (HIGHATOMIC/OOM cold) + the ac construction
        (prepare_alloc_pages: gfp→migratetype, highest_zoneidx,
        preferred_zoneref) + unit pins.
  M-B.11c-c (the C-oracle leg): extend generate_oracle.py with the
  allocation fragments (get_page_from_free_area/expand/
  page_del_and_expand/__rmqueue_smallest/should_try_claim_block/
  find_suitable_fallback/try_to_claim_block/__rmqueue_claim/
  __rmqueue_steal/__rmqueue/rmqueue_buddy/nr_pcp_alloc/rmqueue/
  get_page_from_freelist/prep+__move_freepages_block/move_to_free_list
  + the watermark inlines) + the allocation oracle harness (the
  per-page state model + the alloc dispatch + the corpus runner + the
  dump) + the synthetic corpus (D22's two families — layout-backed +
  synthetic-list, every scenario hand-derived FIRST) + the
  differential runner. THEN M-B.11d consumer units (the buddy state
  feeds the Memory: figures — the ordering becomes load-bearing there;
  the unconditional placement of the free path per the baseline).

   **M-B.11c-b PROGRESS**: piece (1) DONE 2026-12-17 — rust/buddy/src/
   alloc.rs (the fixed-capacity block-list store per (zone, order, mt)
   — ALLOC_LIST_CAP 64, fail-loud overflow, the BuddyFreeModel
   fixed-array precedent; push_tail = the boot free insert / add_head =
   the expand+claim insert / del_head = the __del_page_from_free_list
   head side; get_page_from_free_area head; expand high→low split — the
   upper halves to the HEADS (list_add :1754); page_del_and_expand;
   __rmqueue_smallest the smallest-fit scan) + 11 hand-derived unit
   pins (buddy_alloc_tests — the o2→o0 / o1→o0 / o10→o0 full cascade /
   exact-order / smallest-fit / list-order / mt-isolation / exhaustion
   / overflow / expand-head-insert pins). no_std target compiles
   (x86_64-unknown-none); workspace suite 18 ok targets, 0 failures.
   Piece (2) DONE 2026-12-17 — the fallbacks table (FALLBACKS
   [U]={R,M},[M]={R,U},[R]={U,M} — page_alloc.c:1953-1957) +
   should_try_claim_block (:2244-2284 — order >= 9 OR >= 4 OR
   start_mt R/U OR mobility_disabled) + find_suitable_fallback
   (:2292-2315 — NoClaim/Empty/Found + the fallback_mt; nr_free = the
   order-level block count Σ over mts, free_area_empty = per-mt list
   emptiness — page_alloc.h:301-304) + __rmqueue_steal (:2454-2479 —
   scan order UP, claimable=false, the fallback_mt HEAD +
   page_del_and_expand with the fallback_mt) + the mobility_disabled
   field (the bridge sets it from the free-path result) + 6 unit pins
   (steal from fallback / skip-empty+expand-to-fallback-mt / no-
   fallback→None / the fallback ORDER R-before-U / UNMOVABLE-start /
   smallest-order scan-up). buddy_alloc_tests 17 pins; no_std compiles.
   Piece (3a) DONE 2026-12-17 — the pageblock migratetype map in the
   allocation model (get_pfnblock_migratetype page_alloc.c:441-454 the
   3-bit mask read; set_pageblock_migratetype :524-546 the mobility
   force (mobility_disabled && mt < PCPTYPES → UNMOVABLE) + masked
   write; change_pageblock_range :918-927 the per-pageblock loop over
   1 << (order - 9) blocks; seed_pageblock_mt the bridge's no-force
   copy of the free-path walk product — the walk ran with the mobility
   flag 0, build_all_zonelists sets it LATER without rewriting the
   map). The claim mechanism is decomposed (3a) mt map / (3b) the block
   move (__move_freepages_block + move_to_free_list) / (3c)
   prep_move_freepages_block the page-state count / (4) the claim
   dispatch (try_to_claim_block full+partial + __rmqueue_claim) / (5)
   the boot-time reductions — NO stubs (try_to_claim_block lands whole
   in piece (4)). 5 unit pins (buddy_alloc_tests 22); no_std compiles;
   the lone clippy note (new_without_default) matches free.rs's
   existing pattern. Piece (3b) DONE 2026-12-17 — the block-move machinery:
   remove_pfn (position-agnostic list_del) + move_to_free_list
   (page_alloc.c:833-855 list_move_tail — the block leaves old_mt,
   goes to the TAIL of new_mt at the SAME order) +
   collect_blocks_in_range (the PageBuddy(pfn) pfn-ascending-walk
   equivalent — the block-list heads in [start, end), pfn-sorted via
   insertion sort; the one-pageblock bound <= 512 blocks) +
   __move_freepages_block (move ALL the pageblock's old_mt free blocks
   to new_mt, returns pages_moved; the move_freepages_block WRAPPER
   :2057-2070 = reserve_highatomic's slowpath — D20 out-of-slice).
   5 unit pins (buddy_alloc_tests 27): single / multi-block pfn-order
   (the sort drives the tail appends) / range-limited / append-to-tail
   / order-9 whole-pageblock. no_std compiles. Piece (3c) DONE 2026-12-17 — the zone-straddle guard + the
    page-state count: set_zone_range + zone_spans_pfn (mmzone.h:1227-1230
    — zone_start <= pfn < zone_start + spanned, :1222-1225; the bridge
    copies the boot-verified ZoneSpans geometry; the all-zero default =
    the baseline's empty zone — the guard fails for EVERY pfn,
    fail-loud) + prep_move_freepages_block (page_alloc.c:2007-2055 —
    pageblock_start/end_pfn = ALIGN_DOWN/ALIGN pageblock-flags.h:78-79;
    the zone-straddle guard :2021-2027 → None; num_free = Σ 1<<order
    over the pageblock's free blocks — collect mt=None; the baseline's
    pfn-walk skip == head collection (free blocks disjoint);
    num_movable = 0 for the current slice — no PageLRU / movable-ops
    state yet, the boot-fresh assumption recorded; M-B.11d must grow a
    page-state table before any consumer-page corpus). +
    AllocError::ZoneOutOfRange + 3 lint fixes on piece-(3b) code
    (doc list item + needless_range_loop ×2). 7 unit pins
    (buddy_alloc_tests 34): counts all mts/orders / straddle-start /
    straddle-end / pageblock alignment / default-empty-zone fail-loud /
    empty-pageblock zero-count. no_std compiles; clippy clean (the lone
    new_without_default note matches free.rs's pattern). Piece (4) DONE 2026-12-17 — the claim dispatch, lands WHOLE
    (no stub): try_to_claim_block (page_alloc.c:2324-2389) FULL branch
    (:2334-2341 — current_order >= 9: del_page_from_free_list(block_type)
    + change_pageblock_range(start_type) + expand(start_type) — the del
    and expand mts DIFFER, so page_del_and_expand does NOT apply;
    account_freepages = vmstat) + PARTIAL branch (:2350-2388 — prep_move
    straddle → None; alike_pages: MOVABLE-start = movable / a U-R start
    falling back to a MOVABLE block = pageblock_nr-(free+movable) / else
    0; threshold free+alike >= 1<<8 = 256 OR mobility_disabled →
    __move_freepages_block + set_pageblock_migratetype +
    __rmqueue_smallest). The alike_pages subtraction is SIGNED (i64):
    an order-10 block at a pageblock start makes free_pages 1024 > 512
    → the baseline's int alike goes NEGATIVE (:2367, pageblock_nr_pages
    = 1UL<<pageblock_order, pageblock-flags.h:75); usize would
    underflow+diverge. The boost_watermark/ALLOC_KSWAPD branch (:2348)
    is a DEAD boot-time reduction (watermark HIGH=0 boot-fresh →
    max_boost=0 → boost_watermark false; side-effect-only — zone flag +
    kswapd wakeup) — the alloc_flags param (feeds only it) is omitted.
    __rmqueue_claim (:2399-2448 — scan MAX_PAGE_ORDER 10 DOWN to
    min_order; find_suitable_fallback claimable=TRUE; EMPTY→continue /
    NOCLAIM→break; peek the head (get_page_from_free_area :886-891, NO
    del) + try_to_claim_block; claimed→return / NULL→continue). min_order
    gate (:2413-2415 — order<9 && ALLOC_NOFRAGMENT → 9; ALLOC_NOFRAGMENT
    = 0x100, page_alloc.h:44-48 CONFIG_ZONE_DMA32=y, reference config).
    9 unit pins (buddy_alloc_tests 43): FULL order-9 (1 pageblock) /
    order-10 (2 pageblocks) / PARTIAL threshold met (order-8, free 256
    >= 256) / not met (free 1 → None) / zone straddle → None /
    mobility_disabled claims+forces (R→U mt map, list stays R) /
    rmqueue_claim FULL via dispatch / NOFRAGMENT min_order gate
    (order-8 fallback: without→Some, with→None) / NoClaim break → None.
    no_std compiles; clippy + cargo check --all-targets warning-free
    (removed the unused MAX_PAGE_ORDER test import I'd added + fixed the
    unneeded mut in prep_move_default_empty_zone_fails, a piece-3c
    leftover that surfaced under --all-targets). NOTE: `cargo check
    --workspace` fails on kernel-x86-64 (dev-profile panic=unwind vs the
    none-target no_std payload) — PRE-EXISTING (stash-confirmed on the
    clean tree), unrelated; the payload builds via xtask (release +
    panic=abort). Piece (5) DECOMPOSED 2026-12-17 (the design §3.10 refinement
    :1484-1508 records the boot-time reductions): (5a) the __rmqueue
    dispatch / (5b) rmqueue_buddy + rmqueue_bulk + nr_pcp_alloc (D19→1)
    / (5c) rmqueue_pcplist + __rmqueue_pcplist + rmqueue (the pcp batch-
    1 pass-through — pcp_allowed_order = order <= PAGE_ALLOC_COSTLY_
    ORDER 3, so order 4-10 skip pcp → rmqueue_buddy DIRECTLY;
    order_to_pindex = 3*order + mt; the pcp list state) / (5d)
    get_page_from_freelist (the zonelist walk — watermarks 0 → the
    FIRST zone with a non-NULL rmqueue) + the ac construction
    (prepare_alloc_pages: gfp→migratetype, highest_zoneidx,
    preferred_zoneref). Piece (5a) DONE 2026-12-17 — the __rmqueue
    dispatch (rmqueue_dispatch + the RmqueueMode enum, page_alloc.c:
    2492-2555): the NORMAL → CMA → CLAIM → STEAL fallthrough. The
    IS_ENABLED(CONFIG_CMA) balance block (:2497-2510) is compile-
    excluded (CONFIG_CMA unset — reference config); the RMQUEUE_CMA
    case body (:2527-2533) is a NO-OP (CONFIG_CMA unset →
    __rmqueue_cma_fallback the NULL stub :1964-1966; the corpus sets no
    ALLOC_CMA) → Cma falls through to Claim. NORMAL →
    __rmqueue_smallest (hit → mode unchanged); CLAIM → __rmqueue_claim
    (hit → mode RESET Normal — "Replenished preferred freelist");
    STEAL → __rmqueue_steal (hit → mode Steal; gated on
    !ALLOC_NOFRAGMENT). The sticky *mode (rmqueue_bulk's batch state —
    boot batch=1 → no sticky). 7 unit pins (buddy_alloc_tests 50):
    NORMAL smallest hit / miss→claim hit (mode reset) / miss→claim
    NoClaim→steal hit (mode Steal) / the steal gate (mode Steal:
    without NOFRAGMENT→Some, with→None) / Cma falls through to claim /
    Steal input skips smallest+claim (the preferred-mt block untouched)
    / all-miss → mode unchanged. no_std compiles; clippy + check
    --all-targets warning-free. Piece (5b) DONE 2026-12-17 — the buddy allocation workers:
    nr_pcp_alloc (D19 boot pageset — high=0 < base_batch=1 → the
    `if (high < base_batch) return 1` gate :3314-3315; the batch logic
    beyond is dead at boot; the model does NOT track per-cpu pageset
    state — the true pagesets come with the SMP/slab units, D19) +
    rmqueue_buddy (:3247-3301 — the order > PAGE_ALLOC_COSTLY_ORDER +
    pcp-miss direct worker: zone->lock implicit (single-threaded host
    model); the ALLOC_HIGHATOMIC / OOM-atomic / reserve_highatomic
    paths are cold — D20 recorded unmodeled; the do-while
    check_new_pages is a SINGLE iteration (boot-fresh: MEMORY_HOTPLUG +
    PAGE_REPORTING unset → is_check_pages_enabled false); __rmqueue
    runs with a local rmqm=NORMAL → rmqueue_dispatch) + rmqueue_bulk
    (:2562-2597 — up to count pages via the sticky-mode __rmqueue loop
    under a single zone->lock hold, list_add_tail in physical-page
    order; boot count=1 (D19 pass-through) → a single __rmqueue, rmqm
    stays Normal; `out` = the fixed-capacity pcp-list buffer, the
    pass-through caller starts from an EMPTY list). 7 unit pins
    (buddy_alloc_tests 57): nr_pcp_alloc→1 / rmqueue_buddy direct
    alloc / empty→None / routes-through-dispatch-claim / rmqueue_bulk
    single pass-through / multiple physical-order / stops-when-empty.
    no_std compiles; clippy + check --all-targets warning-free. Fixed
    15 frozen-line cites against the tree pre-commit (nr_pcp_alloc
    start/gate, BOOT_PAGESET :6080-6081, rmqueue_buddy/rmqueue_bulk
    internal refs). Piece (5c) DONE 2026-12-17 — the pcp pass-through cluster + the
    rmqueue entry (D19): pcp_allowed_order (:679-688 — order <=
    PAGE_ALLOC_COSTLY_ORDER 3, mmzone.h:63; the THP is_pmd_order branch
    dead, CONFIG_TRANSPARENT_HUGEPAGE unset) + rmqueue_pcplist
    (:3400-3429 wrapper: pcp_spin_trylock no-op single-threaded;
    free_count>>=1 + PGALLOC/zone_statistics vmstat not modeled) +
    pcp_refill_pop (mirrors __rmqueue_pcplist :3355-3397 — boot-fresh
    pcp list EMPTY → nr_pcp_alloc(1) + rmqueue_bulk(1, transient
    buffer) → pop head; ALLOC_HIGHATOMIC→NULL cold D20; do-while
    check_new_pages single iteration; pcp->count nets 0 per call —
    transient, not modeled) + the rmqueue entry (:3442-3469 —
    pcp_allowed_order → rmqueue_pcplist pass-through / rmqueue_buddy;
    preferred_zone + gfp_flags dropped (vmstat/unused); the out:
    ALLOC_KSWAPD ZONE_BOOSTED_WATERMARK boost check dead (ALLOC_KSWAPD
    unset + the boost path dead — piece 4); VM_BUG_ON_PAGE(bad_range)
    debug not modeled). SCOPE REFINEMENT vs the preliminary note:
    order_to_pindex (:655-665 = 3*order+mt, THP dead) + the persistent
    per-cpu NR_PCP_LISTS(=12) array are DEFERRED (D19 — the true
    per-cpu pagesets come with the SMP/slab units); the pass-through
    uses a transient batch=1 buffer. The pcp/buddy split is NOT
    observable in the boot outcome (both reduce to a single
    rmqueue_dispatch(mode Normal) — D19 batch=1; the OOM/atomic retry
    cold D20) — recorded. 5 unit pins (buddy_alloc_tests 62):
    pcp_allowed_order boundary (0-3 true / 4-10 false) / order-0 pcp
    pass-through / order-3 costly-boundary pcp / order-4 buddy path /
    empty→None. no_std compiles; clippy + check --all-targets
    warning-free. Piece (5d) DECOMPOSED 2026-12-17 into (5d-i) the gfp decode /
    (5d-ii) the AllocContext + ac construction (prepare_alloc_pages
    :5161-5207 reductions: cpusets disabled-at-boot, should_fail
    unset, alloc_flags_cma=0 (CMA unset), spread_dirty_pages not
    modeled, preferred_zoneref = first_zones_zonelist) / (5d-iii) the
    get_page_from_freelist zonelist walk (:3829-4015 — watermarks 0 →
    the FIRST zone with a non-NULL rmqueue; node_reclaim / cpuset-
    fallback / zonelist_iter-cookie D20-recorded). Piece (5d-i) DONE
    2026-12-17 — the gfp decode: gfp_migratetype (page_alloc.h:310-324
    — mobility_disabled → UNMOVABLE else (gfp & GFP_MOVABLE_MASK 0x18)
    >> GFP_MOVABLE_SHIFT 3: __GFP_MOVABLE 0x8 → MOVABLE, __GFP_-
    RECLAIMABLE 0x10 → RECLAIMABLE, both → 3 the VM_WARN invalid) +
    gfp_zone (gfp.h:134-143 via the GFP_ZONE_TABLE :106-115 — the 8
    valid zone-bit combinations (GFP_ZONEMASK 0xF); OPT_ZONE_DMA =
    ZONE_DMA (CONFIG_ZONE_DMA=y), OPT_ZONE_HIGHMEM = ZONE_NORMAL
    (HIGHMEM unset — x86_64), OPT_ZONE_DMA32 = ZONE_DMA32 (CONFIG_-
    ZONE_DMA32=y); the invalid combinations (GFP_ZONE_BAD bits 3,5,6,
    7,11,13,14,15) trip the baseline's VM_BUG_ON (gfp.h:141) → the
    model panics (fail-loud; the corpus produces none)). The zone
    encoding matches (ZONE_MOVABLE unconditional mmzone.h:969,
    ZONE_DEVICE unset → __MAX_NR_ZONES=4 = the model's MAX_NR_ZONES).
    5 unit pins (buddy_alloc_tests 67): migratetype no-bits /
    movables / both / mobility_disabled / gfp_zone 8 valid combos /
    invalid → panic. no_std compiles; clippy + check --all-targets
    warning-free. Piece (5d-ii) DONE 2026-12-17 — the AllocContext + ac
    construction: the AllocContext struct (page_alloc.h:79-100 — the
    boot fast-path fields migratetype + highest_zoneidx; zonelist /
    preferred_zoneref / nodemask BRIDGE-PROVIDED (the M-B.10 zonelist
    order — single node → node 0); spread_dirty_pages vmstat unmodeled;
    reclaim_compact_order slowpath D20; alloc_flags a SEPARATE walk
    parameter — prepare_alloc_pages leaves it unchanged at boot:
    alloc_flags_cma=0 CMA-unset, cpusets disabled-at-boot) +
    prepare_alloc_context (:5161-5207 — gfp → migratetype
    (gfp_migratetype) + highest_zoneidx (gfp_zone); reductions
    recorded: node_zonelist :5167 bridge-provided, nodemask :5168
    single-node none, cpusets_enabled :5171-5181 disabled-at-boot
    (CPUSETS_V1 unset — design :1355) skip, might_alloc :5183 debug,
    should_fail_alloc_page :5189-5191 fault-injection unset,
    alloc_flags_cma :5193 CMA-unset→0, spread_dirty_pages :5196 vmstat,
    preferred_zoneref=first_zones_zonelist :5203-5204 bridge-provided).
    3 unit pins (buddy_alloc_tests 70): gfp-kernel-like→UNMOVABLE+
    NORMAL / decode (__GFP_MOVABLE→MOVABLE+NORMAL, __GFP_DMA→
    UNMOVABLE+DMA, MOVABLE|DMA32→MOVABLE+DMA32, __GFP_RECLAIMABLE→
    RECLAIMABLE+NORMAL) / mobility_disabled→UNMOVABLE. no_std
    compiles; clippy + check --all-targets warning-free. Piece (5d-iii) DONE 2026-12-17 — get_page_from_freelist
    (:3829-4015 — the boot-reduced zonelist walk: iterate the
    bridge-provided zonelist (the M-B.10 node-0 order), skip zones
    above highest_zoneidx (the :3856 filter), rmqueue each zone
    (try_this_zone :3977-3980), the FIRST non-NULL → return.
    Reductions recorded: watermarks 0 → zone_watermark_fast ALWAYS
    passes (:3936-3939) → the fallback watermark / node_reclaim /
    deferred_pages / NO_WATERMARKS paths (:3944-3974) are NEVER
    reached; cpusets disabled-at-boot (:3861-3864); single node → the
    no_fallback remote retry (:3894-3906, nr_online_nodes>1) +
    skip_kswapd_nodes (:3917-3920, :4000-4003) never fire;
    cond_accept_memory (UNACCEPTED_MEMORY unset); the post-loop
    no_fallback retry (:4009-4012) — the corpus sets no
    ALLOC_NOFRAGMENT (design :1503); preferred_zone NULL (:3845-3847)
    ≡ the loop fallthrough; prep_new_page (:3981) consumer-era
    M-B.11d; vmstat not modeled). 4 unit pins (buddy_alloc_tests
    74): single zone / first-zone-wins (walk order) / highest_zoneidx
    filter (ZONE_MOVABLE skipped at highest_zoneidx ZONE_NORMAL) /
    all-miss → None. no_std compiles; clippy + check --all-targets
    warning-free.

    ★ M-B.11c-b ALLOCATION CORE COMPLETE 2026-12-17 ★ — the full
    buddy allocation model implemented + pinned (buddy_alloc_tests
    74; no_std; clippy + check --all-targets warning-free): store +
    smallest/expand (1) / fallbacks + steal (2) / pageblock mt map
    (3a) / block-move (3b) / prep_move zone-straddle (3c) / claim
    dispatch (4) / __rmqueue dispatch (5a) / buddy workers
    nr_pcp_alloc+rmqueue_buddy+rmqueue_bulk (5b) / pcp pass-through +
    rmqueue entry (5c) / gfp decode (5d-i) / AllocContext + ac
    construction (5d-ii) / get_page_from_freelist zonelist walk
    (5d-iii). The D21 block-list representation + the D22 oracle
    corpus design (§3.10 :1438-1483) are the spec.
    NEXT: M-B.11c-c — the C-oracle leg (the allocation differential
    AUTHORITY): extend tools/oracle/buddy-free with the allocation
    fragments (get_page_from_free_area/expand/page_del_and_expand/
    __rmqueue_smallest/should_try_claim_block/find_suitable_fallback/
    try_to_claim_block/__rmqueue_claim/__rmqueue_steal/__rmqueue/
    rmqueue_buddy/nr_pcp_alloc/rmqueue/get_page_from_freelist/prep+
    __move_freepages_block/move_to_free_list/watermark inlines) + the
    allocation harness (per-page state) + the synthetic corpus (D22
    both families, HAND-DERIVED FIRST) + the differential runner
    (FERRINUX_BUDDYFREE_DUMP-style env, --test target filter). The
    claim/steal/expand fidelity points (§3.10 :1509-1534) are the
    intricate parts — the partial-claim threshold is the hardest
    (the oracle cross-check is the authority, the M-B.9c/B4-B8
    precedent).
  M-B.11c-c STARTED 2026-12-17 — the C-oracle leg (the allocation
    differential AUTHORITY): NEW tool dir tools/oracle/buddy-alloc/
    (the buddy-free tool stays frozen as recorded M-B.11b evidence).
    (c-1) SCAFFOLDING DONE: generate_oracle.py imports the buddy-free
    generator (helpers + the 54-fragment free chain — the layout-back
    family runs the boot free path first, D22 family 1) + adds the
    35-fragment ALLOC chain (mmzone.h zone_end_pfn/wmark_pages/
    high_wmark_pages/zone_spans_pfn; page_alloc.h free_area_empty/
    gfp_migratetype; gfp.h gfp_zone; page_alloc.c order_to_pindex/
    pcp_allowed_order/move_to_free_list/del_page_from_free_list/
    get_page_from_free_area/expand/page_del_and_expand/__rmqueue_
    smallest/__move_freepages_block/prep_move_freepages_block/
    move_freepages_block/boost_watermark/should_try_claim_block/
    find_suitable_fallback/try_to_claim_block/__rmqueue_claim/
    __rmqueue_steal/__rmqueue/rmqueue_bulk/rmqueue_buddy/nr_pcp_alloc/
    __rmqueue_pcplist/rmqueue_pcplist/rmqueue/__zone_watermark_
    unusable_free/__zone_watermark_ok/zone_watermark_ok/
    zone_watermark_fast — 89 fragments total, provenance.json; the
    IS_ENABLED set extended CONFIG_CMA/CONFIG_TRANSPARENT_HUGEPAGE
    both pinned unset vs the reference .config). oracle_main.c = the
    buddy-free harness COPY + the ALLOC EXTENSION section (gfp/
    GFP/ALLOC/fallbacks/rmqueue_mode/per_cpu_pages+boot_pageset/
    bitops/vmstat-read/cold-path stubs — each cited) + the
    get_page_from_freelist harness copy (the boot-reduced walk —
    watermarks 0 + lowmem_reserve 0 + nr_free_highatomic 0 → the
    observational-equivalence argument recorded inline: watermark-
    fail ⇒ rmqueue-fail; the converse not — both reduce to "advance
    to the next zone") + run_layout/run_free_path/apply_initial_
    lists/run_alloc_scenario + the S/R/B/L/I/Q corpus grammar.
    Harness lessons: glibc sys/cdefs.h predefines __always_inline (the
    #ifndef guard's branch never taken — the fallthrough define moved
    outside); the scenario array is static (the I-record capacity
    × 64 scenarios overflows the stack). (c-2) FIRST SCENARIO A1
    (alloc-syn-smallest-expand — hand-derived FIRST: smallest-fit +
    the expand HEAD-insert order + the partial-claim threshold U-onto-
    M 512 ≥ 256) + the Rust mirror buddy_alloc_oracle_dump.rs (the
    DUMP MIRROR — the synthetic I-record path + the layout-back
    ListSink seed path pre-wired for (c-3)) + run.sh: ★ DIFF-PASS 8
    dump lines identical ★ (the A1 derivation pinned in scenarios.txt
    matches byte-for-byte). NEXT: corpus expansion — A2-A8 synthetic
    (steal / claim-FULL / claim-partial-move / threshold-fail→steal /
    multi-zone zonelist / zone-straddle / NULL-exhaust) + the
    layout-back family (B-scenario layouts → boot free path → alloc
    sequences; the ALLOC_LIST_CAP=64 list-capacity discipline).
  (c-2) CORPUS COMPLETE 2026-12-17 — 12 scenarios (both D22
    families): A1-A9 synthetic (smallest+expand / steal NOCLAIM /
    claim-FULL / claim-PARTIAL+move / threshold-fail→steal / multi-zone
    zonelist / zone-straddle / watermark-fail NULL / ALLOC_NOFRAGMENT
    gate) + B-1..B-3 layout-back (the buddy-free B4 layout → the boot
    free path → two o10 M blocks → the FULL claim / the order-10
    expand cascade / the multi-Q accumulation with the mixed-mt
    lists). All 12 hand-derived FIRST — the derivations matched the
    oracle on the FIRST run (no corrections — the M-B.11b first-pass
    discipline working in both directions). ★ DIFF-PASS 136 dump lines
    identical, 12/12 ★ + the per-alloc conservation (Σ listed + Σ
    allocated == pre-total; Σ vmstat == Σ listed) passes after EVERY
    allocation. Evidence: docs/evidence/mb11c-buddy-alloc-20261217/
    (the dumps + provenance + the run log + the README). CLIPPY
    CORRECTION: the earlier per-piece "clippy zero warnings" verifications
    were a grep artifact (the clippy path line FOLLOWS the warning
    line) — the real state had pre-existing buddy warnings (the doc
    continuations free.rs:13-19/alloc.rs:1112-1113 + the missing
    Default impls + the mirror loop indexing); FIXED here (lib + both
    mirror files; the dump bytes unchanged — re-verified DIFF-PASS).
    Buddy package now clippy + check --all-targets warning-free (the
    e820 crate's pre-existing warnings are out of this unit's scope).
    suite: cargo test -p buddy 84 (74 alloc + 1 alloc-dump + 1 free-
    dump + 8 free + 1 lib); no_std compiles. M-B.11c LANDED (the design
    §3.10 LANDED entry + the PROGRESS work-log entry). M-B.11d-a DONE
    2026-12-17 — the consumer-integration prep design analysis (the
    §3.10 M-B.11d refinement): the scope resolved (the prep layer —
    NOT the real consumers), the page-state design (the per-pageblock
    LRU counter — page_has_movable_ops ALWAYS FALSE in the slice, the
    only nonzero-movable path is PageLRU), the block-list OPEN POINT
    analyzed (the CAP-64 overflow at m2048/m4096 — the decision
    deferred to M-B.11d-d), the D21 reconciliation (the free model =
    the boot producer, the alloc model = the runtime owner).
    M-B.11d-b DONE 2026-12-17 — the page-state table (the per-
    pageblock LRU counter + the mark/unmark API with the LRU-page-
    not-free scan + prep_move's num_movable read side + the 12 hand-
    derived pins — suite 96; the oracle regressions byte-identical;
    the payload zero-footprint proven). M-B.11d-c DONE 2026-12-17 —
    the oracle corpus lifting the discipline (the `X <pfn>` records +
    the harness PageLRU real flag read + the 5 nonzero-movable
    partial-claim scenarios (A11-A15: the single-variable differential
    pairs + the consumer-flow shape) + the mirror support — DIFF-PASS
    176 dump lines, 17/17 scenarios; the first 136 IDENTICAL to the
    M-B.11c-c evidence (the pre-existing scenarios behavior-neutral
    under the real read); the two first-pass derivation slips caught
    by the mirror pins + corrected against the frozen source (the mt
    encoding + the expand page[size] form — the M-B.9c precedent)).
    M-B.11d-d STARTED 2026-12-17 — the D16 OPEN POINT RESOLVED (d-d-1:
    option (a): uniform CAP 64 → 1024 as a CONST GENERIC —
    `BuddyAllocModel<CAP>`; the payload config ALLOC_LIST_CAP = 1024
    = the 4 GiB/4 MiB theoretical bound; the host tests + the oracle
    mirror instantiate 64 (the 1.4 MB CAP-1024 model overflows the
    2 MiB libtest stack — the empirical discovery); the design §3.10
    point-4 RESOLVED entry records the derivation; the suite 96 +
    the DIFF-PASS 176/558 byte-identical + no_std build + clippy
    clean — commit 6834e42). M-B.11d-d-2 DONE + M-B.11d-d-3 DONE
    2026-12-17 — the payload bridge (del_pfn + the Mb11SeedSink +
    the seeded run + the full prep + the per-cell conservation + the
    sentinels) + the boot matrix ×8 (reg ×4 strict DIFF-PASS + flag
    ×4 meminfo/zonemap DIFF-PASS; **0 FERRINUX-PANIC-MODEL markers** —
    the conservation passed ALL FOUR real geometries = the empirical
    CAP-1024 test; bss 83K→1505K / reserved→1652K — the §3.4
    image-specific class; the available+reserved == total identity ×4;
    the TOTALs = the goldens). **M-B.11d COMPLETE — the buddy unit
    (M-B.11a-d) COMPLETE** (design §3.10 LANDED entry; evidence
    docs/evidence/mb11d-buddy-alloc-integration-20261217/). M-B.12a COMPLETE 2026-12-17 —
    the consumer-era design analysis (the runtime free path): the
    analysis section §3.11 (the scope proposal: M-B.12 = the runtime
    free path — the buddy model's free side; the slab era = M-B.13+;
    the full chain recon with cites; the prepare slice reduction —
    the config pins verified; the new model surfaces — the
    single-drop refcount + the pcp free side + the D21
    cross-boundary coalescing; the verification/decomposition
    proposals; AND the 5 open items RESOLVED: the `W <pfn> <order>`
    grammar proposal + THE PAGESET RESOLUTION (the boot pageset
    high-0/batch-1 makes nr_pcp_free return 1 — the D19
    pass-through GENERALIZES to the free side: commit + immediate
    drain-1 → free_one_page, net-zero per record; the persistent-
    state trigger recorded) + the free_high/PCPF state-only landing
    + the page_type no-op + the M-B.13 sequencing note). M-B.12b LANDED 2026-12-17 — the
    library runtime free entry (rust/buddy/src/alloc.rs): the W entry
    `free_page(pfn, order, lru_marked)` — the chain transcription
    ___free_pages :5610 (the single drop — the FreeOnFreePage
    fail-loud) → __free_frozen_pages :2976 (the zone_of + the pcp
    gate) → the pcp path (prepare → commit :2871 → bulk drain :1486
    — the mt re-read at drain) OR the direct path (prepare →
    split_large_buddy :1537 → the merge core free_one_page — the
    alloc-side transcription against the OWNED lists); the buddy
    lookup = the list scan (find_listed — membership IS PageBuddy;
    the found list's mt = the actual list); the to_tail decision =
    buddy_merge_likely :902-917 (the M-B.12b OBSERVABLE surface —
    the boot path's FPI_TO_TAIL does NOT apply at runtime); the
    PcpState (the per_cpu_pages mirror — the boot pageset;
    PCP_LIST_CAP=1 the tightest faithful bound — fail-loud); the
    lru_marked parameter (the caller-driven per-pfn knowledge — the
    counter-only table cannot self-condition). Design §3.11.1 the
    addendum (the 7 implementation decisions + the derivation
    lesson — the XOR slip caught by the pins; the model side was
    never wrong). Verification: 114/114 (99 + 15 pins P1-P14);
    no_std + clippy clean; the oracle DIFF-PASS ×2 unchanged; the
    payload build clean; the boot regression smoke strict DIFF-PASS.
    M-B.12c LANDED 2026-12-17 — the oracle corpus + the differential
    (design §3.11.2 + addendum; tools/oracle/buddy-alloc/): the W
    grammar (base-0 parse — the first-pass %lx slip caught) + the
    W/P dump records (the pcp pass-through structural check + the
    state-only fields' evolution) + the 9 runtime-free frozen
    fragments (put_page_testzero/set_page_refcounted/pindex_to_order/
    nr_pcp_high/nr_pcp_free/free_pcppages_bulk/
    free_frozen_page_commit/__free_frozen_pages/___free_pages — 98
    fragments total) + the refcount linchpin (Q-success
    set_page_refcounted :5563-5564 meets W's put_page_testzero) +
    the harness M-B.12c extension block + the mirror's unified
    Record stream (Q/W interleaved — output-neutral) + the map seed +
    the mobility gate + the marked-set tracking + the W conservation
    + the sanity pins B1-B6 + the 6 W scenarios (B1 D21 loop /
    B2-B3 merge-likely pair / B4 direct path / B5 X→Q→W / B6
    resolution-3 bound). The free_count >>= 1 discovery (the
    two-writer census :2909-2910 + :3418 — the "not modeled"
    reduction LIFTED — B1 pins it). Verification: DIFF-PASS 260
    (23 scenarios) + 558 (free, unchanged); cargo test -p buddy
    114/114. M-B.12d LANDED 2026-12-17 — the payload integration +
    the boot matrix ×8 (design §3.11.3; evidence
    docs/evidence/mb12d-runtime-free-integration-20261217/): the
    flag-boot allocator exercise (mb12_allocator_exercise — the
    Q/W sequence over the seeded model: Q1/Q2 o0 + W o0 ×2 (the pcp
    path) + Q3 o2/W o2 (the high-order pcp) + Q4 o4/W o4 (the DIRECT
    path) — the conservation (D22) after EVERY Q/W + the pcp
    structure (the drain-1 bound) after every W + the loop closure;
    the runtime sentinels fail-loud; D17 silent-on-success) + the
    boot matrix ×8 (reg ×4 strict compare_boot DIFF-PASS + flag ×4
    meminfo/zonemap DIFF-PASS; 0 FERRINUX-PANIC-MODEL markers ×8 —
    the exercise passed ALL FOUR real geometries; available+reserved
    == total HOLDS ×4; the TOTALs = the goldens). **THE FOOTPRINT
    FINDING** (recorded, NOT an M-B.12d regression — M-B.12b's): the
    ~1.4 MiB MB11_ALLOC_MODEL moved .bss → .data (bss 1505K→83K /
    rwdata 0K→1421K) — M-B.12b's PcpState::new() sets batch=1
    (NON-ZERO) → the const initializer is no longer all-zero → the
    zero-fold breaks → the model lands in .data (PROGBITS, loaded).
    Correctness impact NONE (the .data loads batch=1 explicitly —
    MORE robust than .bss's QEMU-zeroing reliance; the exercise
    passed). Footprint: payload.bin ~110K→1.5 MB (the .data ~99.9%
    zeros); the on-disk image stays SMALL (gz 25K / image 35K —
    the zeros compress); reserved 1652K→1668K (+16K — the code
    growth 56K→71K). The compaction option (library new_zero() +
    runtime init_boot_pageset(), OR explicit .bss zeroing in the
    entry code) recorded as a FOLLOW-UP candidate (the robustness/
    footprint trade-off — a separate decision, not actioned). **M-B.12
    (a/b/c/d) COMPLETE — the buddy runtime free path COMPLETE.**
    M-B.12e LANDED 2026-12-17 — the BSS initialization fix + the
    model compaction (design §3.11.4; evidence
    docs/evidence/mb12e-bss-init-compaction-20261217/): (1) the
    explicit .bss zeroing (entry32, the head_32.S:80-88 primitive —
    rep stosl over [ferrinux_bss_start, ferrinux_bss_end); the .bss
    statics no longer rely on QEMU's zeroed RAM — protocol-guaranteed
    init; disassembly-verified); (2) the model compaction — the library
    additions (new_zero() all-zero pcp + init_boot_pageset() runtime
    pageset, ADDITIVE — new() unchanged) + the payload static →
    new_zero() (.bss) + mb11 prep init_boot_pageset(); MB11_ALLOC_MODEL
    `d`→`b` (.data→.bss); **payload.bin 1.5 MB → 74 KB (20x
    reduction)**; .data 1456K→64B / .bss 83K→1513K; the pins P15-P18
    (new_zero all-zero / init applies / new_zero+init==new / drain-1
    identical). Verification: cargo test -p buddy 118/118; buddy
    no_std + clippy clean; oracle DIFF-PASS 260 + 558 unchanged; the
    boot matrix ×8 (reg ×4 strict + flag ×4 meminfo/zonemap DIFF-PASS;
    0 markers ×8 — the exercise's drain-1 bound passed with the RUNTIME
    pageset + the model in .bss). **The M-B.12d footprint finding
    RESOLVED.** M-B.13a (slab era) initial scope recon RECORDED (the
    boot chain mm_core_init → memblock_free_all → mem_init [slice
    endpoint] → kmem_cache_init [SLUB entry, mm_init.c:2670]; the SLUB
    scope ~12.6K lines; the config pins; the open scope questions).
    M-B.13a design analysis RECORDED 2026-12-17 (design §3.12) — the
    slab era (SLUB) roadmap: the boot chain (mm_core_init → memblock_
    free_all → mem_init [slice endpoint] → kmem_cache_init [SLUB
    entry] → kmem_cache_init_late → vfs_caches_init) + the SLICE
    EXTENSION past mem_init; the architecture map (kmem_cache/slab/
    the v7.3.9 NOVEL sheaf per-CPU layer [slab_sheaf objects[] LIFO +
    slub_percpu_sheaves main/spare/rcu_free]/kmem_cache_node; the
    alloc path alloc_from_pcs fast → ___slab_alloc slow → allocate_slab
    → alloc_slab_page → BUDDY; the geometry calc_slab_order); THE
    observable surface — the golden boot line `SLUB: HWalign=64,
    Order=0-3, MinObjects=0, CPUs=4, Nodes=1` (VERIFIED in the
    reference goldens — the payload differential target) + the alloc/
    free behavior (oracle) + the consumers; the reductions (MEMCG/
    FREELIST_RANDOM/HARDENED/SLUB_STATS unset, SLUB_DEBUG _ON unset,
    single-threaded BSP, single node, kfence/SLAB_TINY unset); the
    decomposition M-B.13a-f (analysis → core lib+init+"SLUB:" line →
    sheaf+alloc/free → oracle → payload+boot matrix → consumers). The
    6 open items recorded (the sheaf RCU machinery / slab merging /
    sysfs scope / kmalloc index / SLUB_DEBUG boundary / consumer
    geometry — each resolves by the subunit's chain reconstruction).
    M-B.13b IN PROGRESS 2026-12-17 — the SLUB core library. The
    GEOMETRY CORE LANDED (rust/slub/ crate scaffolded — workspace
    member, no_std + forbid(unsafe), depends on buddy; src/geometry.rs
    = the slab order-selection core: PAGE_SHIFT/SIZE, MAX_PAGE_ORDER
    10, MAX_OBJS_PER_PAGE 32767, OO_SHIFT/MASK, ENOSYS; fls/fls64;
    get_order(size)=fls64((size-1)>>12) (getorder.h); order_objects;
    the KmemCacheOrderObjects pack (oo_make/oo_order/oo_objects);
    calc_slab_order; calculate_order (the full order selection —
    min_objects from nr_cpus, the fraction 16/8/4/2 waste loop, the
    -ENOSYS fallback). The 10 geometry pins G1-G10 (hand-derived:
    fls/get_order/order_objects/oo-pack/calc_slab_order/calculate_order
    boot-config + nr_cpus-fallback + explicit-min_objects + ENOSYS
    path). Verification: cargo test -p slub 10/10; no_std build +
    clippy 0 slub warnings; buddy unaffected. The G5 pin surfaced the
    oo-pack contract (order_objects <= OO_MASK; the baseline's
    MAX_OBJS_PER_PAGE 32767 + step-4 guard guarantee it).
    M-B.13b cache descriptor LANDED 2026-12-17 (src/cache.rs): the
    slab_flags reference-config bit layout (the enum _slab_flag_bits
    positions CONFIG-compacted — MEMCG/DEBUG_OBJECTS/KASAN/KFENCE/
    FAILSLAB/SLAB_OBJ_EXT unset, SLUB_TINY unset → RECLAIM_ACCOUNT
    present; NO_SHEAVES=1<<17; config-verified against the resolved
    .config) + the KmemCache structure (the scoped geometry/init/
    alloc fields — the deferred fields tracked per §3.12 point 7's
    pfn-level model) + the KmemCacheArgs + the ALIGN/ALIGN_DOWN/
    IS_ALIGNED helpers. The pins C1-C4 (the flag bit layout + the
    debug-mask + the align helpers + the args defaults); 14/14 slub
    tests; clippy 0.
    M-B.13b cache geometry LANDED 2026-12-17 (src/cache.rs +
    src/kmalloc.rs): calculate_sizes (the debug-off cache geometry —
    the word-align / freelist-offset / align / order / allocflags /
    sheaf / oo computation, slub.c:8020-8173) + calculate_sheaf_
    capacity (the gates + the base formula + the kmalloc-bucket
    adjustment) + the kmalloc bucket geometry (src/kmalloc.rs — the
    kmalloc_info/kmalloc_size_index tables + kmalloc_size_roundup; the
    x86-64 minalign==ARCH_KMALLOC_MINALIGN==8 no-realignment verified)
    + the GFP constants (the reference-config gfp_types.h bits:
    __GFP_COMP 1<<18, __GFP_DMA 1<<0, __GFP_DMA32 1<<2,
    __GFP_RECLAIMABLE 1<<4) + the KmemCacheArgs align/ctor fields.
    The pins K1-K3 (the bucket tables + roundup + the sheaf bucket
    adjustment) + S1-S3 (the sheaf gates/formula/floor) + Z1-Z9
    (calculate_sizes: common/no-sheaves/kmalloc-skip/hwcache-align/
    order3/rcu-freeptr/ctor-freeptr/allocflags/order-failure); 32/32
    slub tests; no_std build + clippy 0; buddy 118 + oracle 260/558
    unaffected.
    M-B.13b "SLUB:" banner LANDED 2026-12-17 (src/init.rs): the
    cache-line geometry (L1_CACHE_SHIFT 6 / L1_CACHE_BYTES 64 /
    cache_line_size — the reference CONFIG_X86_L1_CACHE_SHIFT=6) + the
    slub tunables (the reference-config defaults: slub_min_order 0 /
    slub_max_order PAGE_ALLOC_COSTLY_ORDER 3 / slub_min_objects 0) +
    the "SLUB:" banner (kmem_cache_init's pr_info — THE first
    observable; write_slub_banner formats the message content; the
    golden "[ 0.079371] SLUB: HWalign=64, Order=0-3, MinObjects=0,
    CPUs=4, Nodes=1"). The pins I1-I3 (the cache-line/tunables + the
    reference banner + the formatting generality); 35/35 slub tests;
    no_std build + clippy 0; buddy 118 unaffected. NEXT within
    M-B.13b boot-cache creation geometry LANDED 2026-12-17
    (src/boot.rs): calculate_alignment (slab_common.c:128-150 — the
    HWCACHE_ALIGN ralign halving loop + the arch minalign floor 8 +
    the word-align) + the arch constants (ARCH_SLAB_MINALIGN 8 /
    ARCH_KMALLOC_MINALIGN 8 / arch_slab_minalign 8 — x86 no overrides,
    verified) + create_boot_cache (slab_common.c:711-740 — the
    SLAB_KMALLOC align floor 1<<(ffs-1) + the do_kmem_cache_create
    geometry path + the -EINVAL panic). The boot-cache inputs are the
    REFERENCE-BINARY disassembly facts (evidence
    mb13b-boot-cache-geometry-20261217): kmem_cache_node size 64 /
    flags 0x20010; kmem_cache size nr_node_ids*16+184 = 200 / 0x20010
    (offsetof per_node 0xb8 + per_node_ptrs 16 — cross-checked:
    kmem_cache_node = qspinlock+pad+nr_partial+partial+[SLUB_DEBUG
    fields] = 64). The pins A1-A5 + B1-B3 (the B3 panic via
    catch_unwind).
    M-B.13b kmalloc cache creation geometry LANDED 2026-12-17
    (src/kmalloc.rs): the type enumeration (NORMAL 0 / RECLAIM 1 /
    DMA 2 / NR 3 — NO DMA32 enumerator in this tree) + the name table
    ("kmalloc-" / "kmalloc-rcl-" / "dma-kmalloc-" × the short sizes
    96/192/8/.../8k) + the per-type flags (0 / RECLAIM_ACCOUNT /
    CACHE_DMA, | KMALLOC → 0x8/0x4008/0x28) + __kmalloc_minalign 8
    (dma_get_cache_alignment 1 → no bucket re-alignment, aligned_idx
    == idx) + the index sequence [1, 2, 3..13] ×3 types = 39 caches +
    create_kmalloc_cache_geometry (the order progression: 8-192 → 0,
    512 → 1, 1k → 2, 2k-8k → 3). The pins K4-K9; 49/49 slub tests;
    no_std + clippy 0; buddy 118 + oracle 260/558 unaffected.
    M-B.13b's DERIVABLE surface is COMPLETE (geometry core +
    descriptor + calculate_sizes/sheaf + banner/tunables + boot/kmalloc
    creation geometry); the init chain's bootstrap/sequence fragments
    need the allocation machinery (kmem_cache_zalloc → allocate_slab →
    buddy) → sequenced into M-B.13c per the §3.12 refinement clause.
    M-B.13c DESIGN ANALYSIS LANDED 2026-12-17 (design §3.13 — the
    full object-flow reconstruction from the frozen source): the
    alloc flow (slab_alloc_node → alloc_from_pcs LIFO sheaf pop →
    ___slab_alloc slow: get_from_partial → new_slab/allocate_slab →
    alloc_slab_page → buddy + the oo→min order fallback →
    alloc_from_new_slab + build_slab_freelist); the free flow
    (kmem_cache_free → virt_to_slab → slab_free → free_to_pcs LIFO
    push → __pcs_replace_full_main barn exchange / flush batch-32 →
    __kmem_cache_free_bulk → __slab_free state transitions →
    __free_slab → buddy); the sheaf lifecycle (slab_sheaf objects[]
    @ 32 ✓ + per-CPU main/spare/rcu_free + node_barn MAX_FULL/EMPTY
    10/10 + init_percpu_sheaves per POSSIBLE cpu — the bootstrap_sheaf
    for sheaf_capacity-0 caches + the sheaf memory KMALLOC-charged
    (32+cap*8 ≤ 512 → kmalloc-512) — 4 sheafs/cache init buddy
    consumption); the freelist machinery (freelist_counters inuse:16/
    objects:15/frozen:1 + the u128 ABA form — runtime cmpxchg128,
    outcome-inert single-threaded; the sequential iter; the identity
    encode/decode — HARDENED off); the reference-config reductions
    (single-threaded BSP/single node/NUMA=y compiled-no-op/debug off/
    RANDOM+HARDENED off/memcg+kasan+kfence+kmemleak+kcsan off/boot
    caches fast-path-back-off/slab merging → M-B.13f). The
    REPRESENTATION decisions (§3.13 point 8 — the pfn-level model
    extends §3.12 point 7): the slab side table keyed by base pfn +
    the freelist in INDEX SPACE (next[i32; MAX_OBJS_PER_SLAB=512] —
    the kmalloc-8 order-0 bound; fail-loud; consumer geometries
    re-verify) + the object identity = (base_pfn << 12) + idx×stride
    + the cache registry (cache_id) + the sheaf storage (SHEAF_CAP
    64; the kmalloc charging) + the barn/node fixed lists + no locks
    (BSP) + the vmstat deltas tracked (M-B.13e meminfo) + rcu_free
    deferred. The decomposition: c.1 slab allocation core → c.2 sheaf
    layer + alloc path → c.3 free path → c.4 init-chain wiring; 14
    open items recorded (§3.13 point 10).
    M-B.13c.1 SLAB ALLOCATION CORE LANDED 2026-12-17 (src/gfp.rs +
    src/slab.rs): the GFP bit constants (the reference-config contiguous
    enum — gfp_types.h:26-59; GFP_BOOT_MASK 0xFFF33F = the init-window
    gfp_allowed_mask — page_alloc.c:210; the kernel_init_freeable
    opening main.c:1662 is AFTER the slab init) + the slab side table
    [SlabEntry; SLAB_CAP=128] keyed by base pfn (tombstone slots; the
    node lists reference the stable pfns) + the object addressing
    (slab_address = base_pfn << 12; object = base + idx×stride; the
    index-space freelist — next[i32; MAX_OBJS_PER_SLAB=512] the kmalloc-8
    order-0 bound, fail-loud, consumer re-verify M-B.13f) + the cache
    registry (CACHE_CAP 64, cache_id) + the node partial list
    (ADD_TO_HEAD, NODE_LIST_CAP 64) + inc/dec_slabs counters + the slab
    vmstat (RECLAIMABLE/UNRECLAIMABLE_B deltas) + the freelist machinery
    (SlabObjIter sequential; build_slab_freelist; get/set_freepointer;
    freelist_detach = get_freelist_nofreeze) + alloc_slab_page → buddy
    (the branch record: NOLOCK/node branches outcome-equivalent single
    node; the get_page_from_freelist alloc_flags 0) + allocate_slab
    (the gfp composition — flags &= mask | allocflags; alloc_gfp =
    (|NOWARN|NORETRY) & ~NOFAIL; the DIRECT_RECLAIM branch never fires
    under the boot mask; the oo→min order fallback; counters/objects/
    cache_id init; account_slab) + alloc_from_new_slab (the take loop +
    inuse + chain + partial + counters; the trylock-discard path dead
    single-threaded) + free_slab (__free_slab — the vmstat unaccount +
    free_page W-convention + the entry clear; mm_account_reclaimed_pages
    boot no-op recorded). The pins G1-G2 + A1 + S1-S3 + R1 + N1 + V1 +
    AL1-AL3 + F1-F2 + FR1 + X1 (16 new; 65/65 slub total); A1 caught
    one hand-derivation arithmetic slip (0x1000 << 12 = 0x1000000, not
    0x10000000 — the mirror right, the pin corrected); the insert
    count-increment bug caught by S1 pre-run. no_std + clippy 0; buddy
    118 + oracle 260/558 unaffected.
    M-B.13c.2 SHEAF LAYER + ALLOC PATH + FREE CORE LANDED 2026-12-17
    (src/sheaf.rs + the c.1 extensions): the decomposition refinement
    (source-analysis-derived — the c.2/c.3 leaf dependency CIRCULAR:
    the alloc refill-failure flush → __kmem_cache_free_bulk/
    __slab_free (free core) while the free __pcs_install_empty_sheaf →
    alloc_empty_sheaf/refill_sheaf (alloc side) — a unit must be
    dependency-closed): c.2 = the sheaf layer + the alloc path + the
    FREE CORE the alloc path calls; c.3 = the pcs-level free path
    (kmem_cache_free entry + slab_free/free_to_pcs/can_free_to_pcs +
    __pcs_replace_full_main + __pcs_install_empty_sheaf + the flush
    family + the bulk-free entries). LANDED: the constants (NR_POSSIBLE_
    CPUS 4 golden, SHEAF_CAP 64, SHEAF_POOL_CAP 320, MAX_FULL/EMPTY_
    SHEAVES 10/10, SHEAF_NONE/SHEAF_BOOTSTRAP sentinels, the GFP masks
    RECLAIM/CONSTRAINT/SLAB_BUG/OBJCGS_CLEAR, GFP_KERNEL/GFP_NOWAIT,
    the SLAB_ALLOC_NEW_SLAB/NO_RECURSE/NO_OBJ_EXT set); Sheaf +
    SheafPool (the slot abstraction of the kmalloc'd sheaf memory —
    the charging path is the observable accounting; the __GFP_ZERO →
    zero-by-construction); PerCpuSheaves/CacheSheaves (the local_
    trylock discipline outcome-inert single-threaded — recorded; the
    BSP = cpu 0); Barn (the array tail = the list head LIFO —
    list_add/list_first_entry pair; the allocated flag = the barn-NULL
    back-off state); KmallocSheafMaps (the c.4 population) +
    kmalloc_type_decode (DMA → Dma; RECLAIMABLE → Reclaim; else Normal
    — MEMCG off) + kmalloc_index_decode (≤192 → the size-index table;
    else fls(size-1)) + kmalloc_charge (__do_kmalloc_node — the
    >KMALLOC_MAX_CACHE_SIZE/0-size fail-loud boundaries); init_
    percpu_sheaves (the bootstrap sentinel ×possible-cpus for
    capacity-0; the charging sheafs otherwise); __alloc_empty_sheaf
    (the NO_RECURSE for SLAB_KMALLOC + the struct_size charging) +
    alloc_empty_sheaf (the NO_RECURSE guard + the OBJCGS strip) +
    free_empty_sheaf + sheaf_flush_unused (the refill-failure flush —
    recorded reachability: fires only on new_slab failure — outside
    the golden window); the free core: DetachedFreelist (the take-order
    index chain — the index-space materialization of the in-object
    next-pointer writes) + build_detached_freelist (the tail-first
    take + the slab grouping + the look-ahead-3 + the compaction swap)
    + __slab_free (the was_full/partial/empty state machine + the
    chain merge + the slab_empty discard — dec_slabs + free_slab) +
    __slab_try_return_freelist (the freelist-NULL gate — always passes
    single-threaded post-detach → the __slab_free fallback DEAD —
    recorded) + __kmem_cache_free_bulk (the do/while group loop); the
    alloc path: get_partial_node_bulk (the HEAD-order scan + the
    min/max break — the first-break UNREACHABLE with min == max —
    recorded + the prefix detach) + get_from_partial_node (the HEAD
    slab take + the remove_partial on exhaustion) + get_from_partial
    (the searchnode + the THISNODE early return; get_from_any_partial
    ≡ None single-node — recorded) + refill_sheaf/refill_objects/
    __refill_objects_node (the FIFO copy → LIFO pop + the try_return
    leftover + the splice tail + the new_slab loop; __refill_objects_
    any ≡ 0 — recorded) + alloc_from_pcs (the LIFO pop + the bootstrap
    size-0 special case + the node boundary) + __pcs_replace_empty_
    main (the full 11-step flow — the gates/spare swap/barn exchange/
    charging/refill/install; the dead branches recorded) + new_slab
    (the bug-mask fail-loud + the RECLAIM|CONSTRAINT mask) +
    ___slab_alloc (the trynode composition + the retry loop + the
    slab_out_of_memory recorded) + slab_alloc_node (the pre-hook mask
    + the post-hook zeroing decision — the object-memory boundary
    recorded) + kmem_cache_alloc + the SlubState umbrella (the c.1
    core + the sheaf layer + the per-cache arrays parallel to the
    registry ids); the c.1 extensions: the SlabError variants (the
    10 new fail-loud) + NodeLists add_partial_tail/detach_partial_
    prefix; cache.rs: KmemCache Copy + the min_partial field +
    calculate_min_partial (slub.c:8861-8862 — max(5, min(10, ilog2/2))).
    The pins SH1-SH12 (12 new; 77/77 slub total) — the in-session
    derivations caught: the SH8 build-scan slip (the scan continues to
    p[0] — the match after the skip → keep + swap), the SH6 to_fill
    source (the CACHE sheaf_capacity — not the sheaf struct field),
    the SH8 buddy-list state (the seeded-unallocated blocks remain on
    the list), the alloc_from_pcs bootstrap-sentinel dereference bug
    (the mirror fixed — the size-0 special case). no_std + clippy 0;
    buddy 118 + oracle 260/558; payload unchanged → boot matrix N/A.
    M-B.13c.3 PCS-LEVEL FREE PATH LANDED 2026-12-17 (src/free.rs):
    kmem_cache_free + virt_to_slab (pub) + slab_free + free_to_pcs +
    can_free_to_pcs + __pcs_replace_full_main (the restart loop: the
    gates/spare-swap/barn-exchange/E2BIG-spare-flush/ENOMEM-charging/
    !allow_spin/try_flush + the restart guard) +
    __pcs_install_empty_sheaf (the 4 branches) + the flush family
    (__sheaf_flush_main_batch batch-32 TAIL order + sheaf_flush_main +
    sheaf_try_flush_main ret semantics) + Barn::replace_full_sheaf +
    BarnReplaceResult; the bulk family (kmem_cache_free_bulk/
    slab_free_bulk/slab_free_freelist_hook/free_to_pcs_bulk/
    __free_to_pcs_batch + the bulk ALLOC side) + kfree_nolock +
    __pcs_flush_all_cpu + the rcu sheaf batching + slab_ksize
    DEFERRED (M-B.13f consumer / out-of-slice — recorded). The pins
    SF1-SF7 (7 new; 84/84 slub total) — the in-session derivations
    caught: the SF1 push-count off-by-one, the SF5 chain-merge internal
    links (next[8] = 9 — the tail 39 → the old head 40), the SF3
    flow-2 spare-full precondition + the flow-5 dummy count (the barn
    cap 10), the SF4 slow-path-2 redesign (the barn-NULL back-off —
    the arbitrary main objects never flushed). no_std + clippy 0;
    buddy 118 + oracle 260/558; payload unchanged → boot matrix N/A.
    M-B.13c.4 INIT-CHAIN WIRING LANDED 2026-12-17 (src/init_chain.rs):
    the kmem_cache_init assembly — desc_zalloc + the do_kmem_cache_create
    tail (min_partial + init_kmem_cache_nodes + init_percpu_sheaves) +
    the DOWN/PARTIAL node branches + early_kmem_cache_node_alloc (the
    self-hosted bootstrap) + bootstrap ×2 (the descriptor MOVE: zalloc +
    memcpy + the partial-slab RE-PARENT + the state move) +
    create_kmalloc_caches (the 39 caches type-major + the UP
    transition) + bootstrap_cache_sheaves/bootstrap_kmalloc_sheaves (the
    39 barns + the 156 mains; the capacity LAST) + the banner. The
    SlubState extensions (slab_state/kmem_cache_id/kmem_cache_node_id) +
    the 2 new SlabError variants (NodeInitFailed/ZallocOom). The MIRROR
    bug caught in-session: the refill_objects new_slab loop lacked the
    success exit (the baseline `if (refilled < min) goto new_slab` falls
    through to out — the mirror looped; the first underfill refill —
    the NORMAL idx7 replace-refill 58 < 60 — exercised it). The pins
    IC1-IC9 (12 new; 96/96 slub total): the full consumption profile —
    9 o0 + 6 o1 blocks; 15 slabs (the inuse/on_partial/freelist/
    node_lists); 157 pool sheafs (156 mains + the 1 replace; the k64
    main size 3 + the spare); 39 barns; the vmstat 86016; the banner
    golden line. The harness stack artifact (the SlubState ~470KB +
    the deep chain frames exceed the default test stack — the
    worker-thread spawn + the boxed return; NOT a baseline behavior
    point — the payload stack measurement is M-B.13e). no_std + clippy
    0; buddy 118 + oracle 260/558; payload unchanged → boot matrix
    N/A.
    M-B.13d ORACLE-DIFFERENTIAL DESIGN ANALYSIS LANDED 2026-12-17
    (design §3.14): the M-B.11b/c-c + M-B.12c C-oracle pattern applied
    to the slab era — the frozen SLUB fragments (~55-65 functions — the
    buddy scale) extracted verbatim + the host harness + the shared
    scenario corpus + the Rust mirror dump + the byte-diff. The CRUX
    decisions resolved: the buddy-backend = a deterministic FIFO stub
    aligned with the seed corpus (the buddy fidelity covered by the
    buddy oracle + the c.1-c.4 pins; the SLUB oracle focuses on the
    slab logic; the pfn sequence aligns → the object addresses align);
    the coupling stubs (struct-slab pfn table / per-cpu single-BSP /
    outcome-inert locks / list.h / vmstat / gfp / the dead config
    paths via the IS_ENABLED pin set); the dump record families (K/L/
    N/H/R/O/V/Q). Decomposition: d.1 (the harness infrastructure +
    the init-chain consumption-profile family — the anchor), d.2 (the
    alloc/free families), d.3 (the stress + edge corpus). d.1
    EXTRACTION LAYER LANDED 2026-12-17 (tools/oracle/slub-init/
    generate_oracle.py): the 34-fragment init-chain set extracted
    verbatim (anchor + brace-balance; provenance out/provenance.json;
    the IS_ENABLED pin CONFIG_MEMCG/SLAB_BUCKETS/SLAB_OBJ_EXT/SLUB_
    TINY=0 + ZONE_DMA=1 vs the reference .config). CORRECTION:
    CONFIG_SLUB_DEBUG=y (NOT unset as earlier recorded) — the mirror
    was ALREADY correct (slab.rs tracks nr_slabs/total_objects via the
    ACTIVE inc_slabs_node/dec_slabs_node slub.c:1711-1723 — now
    EXTRACTED, occurrence 0; cache.rs: __slub_debug_enabled=false,
    SLUB_DEBUG_ON unset). The SLUB_DEBUG branches in the extracted fns
    are runtime-inert for the default caches (no SLAB_POISON/RED_ZONE/
    STORE_USER; n->full empty during init; init_object no-op) → the
    geometry is unchanged (verified §3.14).
    M-B.13d.1 HARNESS IN PROGRESS. The generator extraction layer
    LANDED (42 fragments — the init-chain set + the inc/dec_slabs_node
    + oo/freelist helpers; commits 35746b5/40a43fc). The oracle_main.c
    harness FOUNDATION LANDED (c704b9f — syntax-clean): the macro/
    type/config/IS_ENABLED stubs + the enum/struct models (the frozen
    struct slab/kmem_cache/kmem_cache_node/node_barn/slab_sheaf/
    slub_percpu_sheaves; the freelist_counters anonymous embedding
    FLATTENED — GCC does not promote a named-type anonymous member) +
    list.h + the gfp model + the lock stubs. Derived pins: NR_KMALLOC_
    TYPES=3, KMALLOC_MIN_SIZE=8/SHIFT_LOW=3/SHIFT_HIGH=13, tunables
    slub_min_order=0/max_order=3(PAGE_ALLOC_COSTLY_ORDER)/min_objects=
    0, cache_line_size=64 (L1_CACHE_SHIFT=6).
    Stub chunk 3a LANDED (dbdc017 — the kmalloc tables/tunables/node-
    masks/per-cpu; syntax-clean). CRITICAL KMALLOC-MODEL FINDING (the
    alignment crux, resolved by mirror investigation): the init chain's
    sheaf/barn allocations are kmalloc'd (kmalloc_flags/kmalloc_node),
    and the mirror backs them via sheaf::kmalloc_charge (sheaf.rs:2167)
    = the boundary checks + the ty/idx decode (kmalloc_type_decode/
    kmalloc_index_decode) + the kmalloc_maps.caches[ty][idx] lookup +
    the slab_alloc_node delegation. So the init buddy consumption
    (the ic6 9 o0 + 6 o1 blocks — the kmalloc-cache slabs k64/k128/
    k256/k512 included) is driven by the kmalloc charging, NOT just the
    new_slab calls. The oracle's kmalloc stub MUST reproduce this
    charging (decode + the kmalloc-cache slab allocation) to align the
    pfn sequence. NOTE: 39 kmalloc caches confirmed (13 idx x 3 types:
    NORMAL/RECLAIM/DMA).
    Stub chunk 3b LANDED (WIP — 00554c6): the zone/mt enums + gfp
    decode, the FIFO buddy backend, the slab pfn-table + slab-helpers,
    the vmstat/debug/globals/kmalloc-heap stubs, the fragment #include,
    + the minimal main. FIRST COMPILE surfaced the compiler-enumerated
    missing harness-environment stub surface (~35 — recorded in the
    00554c6 message): the config-off no-ops (obj_exts/memcg/codetag/
    kasan/debugfs/sysfs/cpuhp/freelist_random/setup_kmalloc_cache_index_
    table/...) + the helpers (arch_slab_minalign/setup_object/
    fixup_red_left/calculate_order/alloc_flags_allow_spinning/node_
    partial_state/ilog2/kmalloc_size_roundup/__kmalloc_index/
    reciprocal_value/kmem_cache_flags/kmem_cache_create/...) + the gfp
    bits (__GFP_NORETRY/NOFAIL/NOMEMALLOC, gfp_allowed_mask) + the
    buddy FIFO's multi-pfn ring rewrite (the single-pfn model is
    inadequate for the ic6 9-o0 + 6-o1 layout).
    Stub batch 2 LANDED (1f67fa5): COMPILE GREEN (0 errors; the lone
    -Wall warning = alloc_from_new_slab unused — the gen fragment whose
    caller is the d.2 alloc path) + the ADDRESS WINDOW (slab_address
    returned the raw pfn pseudo-address → the freelist writes SIGSEGV'd;
    fixed: lazy 4 GiB mmap window, addresses = window_base + (pfn << 12),
    the dump subtracts window_base → the mirror identity; harness_virt_
    to_slab added) + the smoke run RAN-TO-END (slab_state=2 UP, caches
    registered, vmstat 4096 = the early-node alloc's genuine buddy
    consumption).
    Batch 3 LANDED — THE CHARGING CRUX RESOLVED: generator extended
    42 → 94 fragments (the alloc-path dispatch layer appended:
    __slab_free family + discarded-slab core, barn ops, partial scan,
    refill family, __pcs_replace_empty_main, alloc_from_pcs,
    pre/post hooks, ___slab_alloc/slab_alloc_node, the kmem_cache_
    alloc/kmalloc entries — so the init chain's kmalloc/descriptor
    calls chain through __do_kmalloc_node → slab_alloc_node → the
    sheaf/barn/partial/refill machinery = the mirror's kmalloc_charge
    path); IS_ENABLED pins extended (NUMA=1, PREEMPT_RT=0 — verified
    vs the reference .config; the PREEMPT_RT assertion caught a real
    gate); 6 pre_lines extraction fixes (return-type-on-previous-line
    signatures); harness batch 3: forward declarations, fail-loud
    dead-branch stubs (alloc_single_from_partial/new_slab,
    free_to_partial_list, __kmalloc_nolock, __kmalloc_large,
    __kmem_cache_free_bulk — each recorded with a corpus-unreachable
    citation), reduction stubs (might_alloc/FAILSLAB/KFENCE/KASAN/
    memcg/alloc-hooks identity/PARTITION_CACHES-off tokens/NUMA
    zonelist walk model/current-mempolicy model/list primitives),
    memdesc_flags_t + enum slab_flags verbatim + bitops primitives +
    the real on-partial bit family (batch-1 no-op models RETIRED),
    __CMPXCHG_DOUBLE = UNUSED (no system_has_freelist_aba; fast path
    #ifdef-excluded → slow path serves; single-threaded inert),
    __fastpath_inline/__always_inline guards. COMPILE GREEN (0 errors
    at 94 fragments) + smoke run RAN-TO-END with charging ACTIVE:
    vmstat unreclaimable 4096 → 81920 (the kmalloc-cache slabs now
    consume seeded blocks). Golden ic6 = 86016 → a 1-page (4096) delta.
    The ic6 CONSUMPTION-PROFILE ALIGNMENT RESOLVED (the kobject fix):
    the harness's struct kobject was an 8-byte stub, but the kernel's
    is 64 bytes (name+entry+parent+kset+ktype+sd+kref+bits) → the
    descriptor cache (kmem_cache) object size = offsetof(per_node) +
    per-node ptrs was 144 (stride 192 → 21 obj/slab → 2 slabs for 41
    descriptors) instead of 200 (stride 256 → 16/slab → 3 slabs). The
    size-faithful kobject transcription (include/linux/kobject.h
    layout) restores offsetof(per_node)=184 → size 200 → the 3rd
    kmem_cache slab. Result: vmstat 86016 (golden ic6) + 15 slabs
    (9 o0 @1000-1008 + 6 o1 @2000-2010) + the pfn→cache assignments
    match the mirror's derivation exactly + both buddy lists drained.
    RECORDED: the harness's charging interleaves the kmalloc-512 (o1)
    slab allocations chronologically (the mirror's derivation narrates
    them last); the o0/o1 buddy queues are independent so the pfn→
    cache assignments + the per-slab final state are unaffected — the
    per-slab inuse/freelist/node_lists verification is the dump
    framework's job (next).
    The SCENARIO RUNNER + DUMP FRAMEWORK LANDED (harness side):
    oracle_main.c's minimal main replaced by the scenario runner (the
    S/B/I record grammar — the buddy precedent) + the first-DIFF-PASS
    dump subset (Q consumption summary / V vmstat / L slab row / N node
    partial list); scenarios.txt created (the IC6 anchor — the 9 o0 +
    6 o1 seed layout). The harness dump RAN + is DETERMINISTIC (58
    lines) + MATCHES the mirror's ic6 derivation exactly: the L records
    (all 15 slabs — kn inuse 41 head 41, kc×3 (16/16/9), k64×2 (64/2),
    k256×2 (16/8), k128 (24), k512×6 (16×5+5); the on_partial bits +
    the freelist heads via the address-window stride decode), Q 15 0 0,
    V 86016 0, the N node_lists (kmalloc-512: 6/96/2010, kmalloc-256:
    2/32/1008, kmalloc-128: 1/32/1007, kmalloc-64: 2/128/1005,
    kmem_cache_node: 1/64/1000, kmem_cache: 3/48/1003).
    The RUST MIRROR DUMP EMISSION LANDED + FIRST INIT-FAMILY DIFF-PASS
    ACHIEVED: slub_init_oracle_dump.rs (S/B/I corpus parse + the 8MB
    worker-thread chain run + the Q/L/V/N emission; L sorted
    base_pfn-ascending — the harness iterates the pfn table, the
    mirror's slot order is insertion order; N sorted cache-name
    byte-order — the harness qsort/strcmp, the mirror String Ord; the
    2 DEAD STATIC slots (registry ids 0,1 — the __initdata statics,
    the bootstrap moved their state to the copies + reset them; the
    kernel list_adds ONLY the bootstrap copies — slub.c:8663) excluded
    from N — the slab_caches surface; the insert-order invariant
    pinned by ic5). Harness N-sort landed (qsort/strcmp +
    ORACLE_MAX_CACHES 64). run.sh (generate → gcc -O2 → oracle →
    cargo test FERRINUX_SLUBINIT_DUMP → byte-diff) — END-TO-END
    DIFF-PASS: 58 dump lines byte-identical. BATTERY: slub 97 tests
    green (incl. the dump test's oracle-independent sanity pins),
    buddy 108+8 green, no_std build clean, clippy slub 0 warnings,
    check --all-targets clean. The stale init_chain_tests.rs header
    fixed (8→9 o0 blocks — the ic6 canonical derivation names).
    **M-B.13d.2a LANDED (commit 5868b3c)**: the free-path extraction —
    the frozen free family (12 fragments: build_detached_freelist +
    __kmem_cache_free_bulk + the flush family + the pcs install/replace
    family + free_to_pcs + can_free_to_pcs + slab_free +
    kmem_cache_free + kfree; the generator dependency order —
    __kmem_cache_free_bulk occurrence 1 = the definition; the
    CONFIG_SLAB_FREELIST_HARDENED: 0 pin). The three d.1 stubs
    RETIRED (kfree/__kmem_cache_free_bulk/kmem_cache_free → the frozen
    bodies); the new reduction stubs cited (kfence_free/slab_free_hook/
    memcg/alloc_tagging no-ops + warn_free_bad_obj/free_large_kmalloc/
    node_state fail-loud unreachable citations + PCS_BATCH_MAX/
    detached_freelist/E2BIG/N_NORMAL_MEMORY/ZERO_OR_NULL_PTR/trace
    no-ops + the virt_to_slab macro + the kfree/kmem_cache_free
    forward declarations). COMPILE GREEN + the INIT regression: the
    ic6 dump UNCHANGED (the no-free window). The bulk-free family
    (kmem_cache_free_bulk/free_to_pcs_bulk/slab_free_bulk) extends
    when the corpus uses count > 1 frees (recorded).
    **M-B.13d.2b LANDED**: the A/F object-flow differential — FIRST
    OBJECT-FLOW DIFF-PASS (186 dump lines byte-identical). Harness:
    the A/F runner (A <name> <count> = kmem_cache_alloc_noprof ×count
    GFP_KERNEL → O record + LIFO stack; F <name> = kmem_cache_free of
    the stack TOP — the runner convention picks the object, the kernel
    call takes the explicit pointer) + the FORK-PER-SCENARIO state
    isolation (fresh globals per child — the mirror's fresh-SlubState
    discipline; the parent waits → the dump order preserved; the
    child's stdio fflush'd before _exit). Mirror: the A/F dispatch
    (cache_id_by_name — the dead-static slots excluded; kmem_cache_
    alloc/free; the O lines) + the corpus parse (A/F records). Corpus:
    ic6 (anchor) + of1 (kmalloc-64: sheaf fast pop ×3 + refill
    get_from_partial 60 from slab 1005 + swap-replace F-into-full-main
    (the spare S(0) < cap → swap) + LIFO re-alloc ×2) + of2
    (kmem_cache: sheaf fast — no barn on the reals). The hand-derived
    O offsets pinned (1004 idx 8/7/6 stride 64; 1005 idx 61; 1003 idx
    9 stride 256). RECORDED limitations: the flush path (sheaf_flush_
    unused/try_main → __kmem_cache_free_bulk → build_detached_
    freelist → __slab_free) is corpus-UNREACHABLE (the swap always
    finds spare < cap on the kmalloc caches; flush needs a ~117-free
    sequence or a spare-NULL cache — and is not dump-visible until the
    H/R records); the bulk-free family (kmem_cache_free_bulk/
    free_to_pcs_bulk/slab_free_bulk) deferred (count=1 frees).
    BATTERY: slub 97 tests (12 targets) green, buddy 118 green, no_std
    clean, clippy slub 0, check --all-targets clean; run.sh END-TO-END
    DIFF-PASS (186 lines).
    **M-B.13d.3a LANDED**: the conservation invariants + the multi-cache
    corpus. Harness: the conservation checks (the buddy-alloc precedent
    — loud abort after every state-changing op): (1) per-slab inuse +
    freelist_count == objects (the freelist walk — FREELIST_HARDENED
    off → get_freepointer identity); (2) vmstat unreclaimable +
    reclaimable == Σ (PAGE_SIZE << order); (3) Σ seeded pages == Σ slab
    blocks + Σ remaining (the seeded-block accumulator). Corpus: of3
    (multi-cache interleaving — kmalloc-64 + kmem_cache, the LIFO
    stack discipline). KNOWN MISMATCH RECORDED (of3 scoped to the safe
    caches): the kmalloc-128 flow (main sheaf empty + no spare + cap
    60 + partial 8 + buddy drained) triggers a multi-level sheaf charge
    (kmalloc-128 replace → alloc_empty_sheaf → kmalloc-512 charge →
    kmalloc-512 refill → slab 2010) where the mirror charges kmalloc-512
    per-alloc (+2: alloc1 +1, alloc2 +1) vs the harness (+1: alloc1 +1,
    alloc2 +0 — the kmalloc-512 sheaf retention across allocs). Both
    sides agree on the init state (cap 60, main_sz 0, spare N) + the
    refill_sheaf semantics (-ENOMEM underfill); the divergence is the
    kmalloc-512 sheaf state across the two allocs. Per-alloc trace
    (d.3a-trace): both sides' alloc1 charge pulls 1 object from slab
    2010 (2010 5→6), but the harness leaves the kmalloc-512 sheaf
    holding 1 object (main=1) while the mirror leaves it empty
    (main=0) → alloc2: harness pops the retained object (+0, 2010
    stays 6), mirror refills (+1, 2010 6→7). The charge path is
    identical (kmalloc_charge → slab_alloc_node → the k512 slow path
    — NO_RECURSE blocks the nested alloc_empty_sheaf); the divergence
    is the k512 slow-path sheaf retention. ROOT CAUSE CONFIRMED
    (d.3a-trace-2, design §3.14 open item (xi)): the harness's frozen
    free_empty_sheaf does kfree(sheaf) → the sheaf-memory object (a
    kmalloc-512 object) returns to kmalloc-512's sheaf (free_to_pcs →
    k512 main +1); the mirror's free_empty_sheaf only does
    sheaf_pool.release (re-zero) — it DISCARDS the charged object,
    missing the k512 sheaf return. The reach: the kmalloc-128 replace
    (no spare + barn empty → alloc_empty_sheaf → the k512 charge;
    refill_sheaf underfills — partial 1007 has 8 < cap 60 + buddy
    exhausted → REFILL_ENOMEM → the free_empty_sheaf path); the
    mirror's free_empty_sheaf doc claimed this path was → "outside the
    golden window" — CORRECTED (of3's kmalloc-128 reaches it). FIX:
    the sheaf pool slot tracks the charged object + source cache_id
    (sheaf_size decode); free_empty_sheaf frees the object (kmem_cache_
    free → the source-cache sheaf return) before the slot release.
    **THE FIX LANDED + VERIFIED (d.3a-trace-2 → fix)**: the Sheaf pool
    slot tracks charged_obj + mem_cache_id (the sheaf_size decode — the
    same decode kmalloc_charge used); free_empty_sheaf kmem_cache_frees
    the charged object (the source-cache sheaf return) before the slot
    release (the charged_obj==0 guard: the directly-allocated test slots).
    of4 (the kmalloc-128 flow — A×3 + F×3) added to the corpus; the
    mirror now matches the harness (k512 main +1 on alloc1, alloc2/3 pop
    the retained object — 2010 inuse 6). ic6/ic7 unbroken (the fix is
    init-safe — free_empty_sheaf is the object-flow path only). BATTERY:
    slub 97 tests green, buddy 118 green, no_std clean, clippy slub 0,
    check --all-targets clean; run.sh END-TO-END DIFF-PASS (316 dump
    lines / 5 scenarios — kmalloc-128 IN the corpus).
    **of5 (order-fallback) LANDED 2026-12-17 (d.3 open item (iii)
    DONE)**: the kmalloc-512 new_slab with the o1 queue empty post-init
    → the min-order (o0) fallback (slub.c:3468-3480: oo = s->min;
    retry; stat ORDER_FALLBACK). Corpus: ic6 seeds + 8 extra o0 blocks
    (3000-3007, seeded AFTER I) + `A kmalloc-512 12` (exhausts
    sheaf/partial → new_slab loop → o1 empty → o0 fallback). Harness:
    fallback slabs 3000/3001/3002 (order 0, 8 objects each; 3002 the
    LIFO top — 1 inuse); O offsets 12296192…12290560 (LIFO pops
    3002→3000); conservation Q 18 5 0 (seeded 29 == blocks 24 +
    remaining 5). Mirror matched (slab.rs:947-952 ↔ slub.c:3468-3480
    — the fallback was already modeled; corpus addition only). Pins:
    V 86016 ×5 + V 98304 ×1 (of5's 3 fallback o0 slabs add 12288);
    L 93 (75 + 18); N 246; O 38 (38 = 10+2+8+6+12). run.sh END-TO-END
    DIFF-PASS (389 dump lines / 6 scenarios). Battery re-green: slub
    97, buddy 118, no_std clean, clippy slub 0, check clean.
    **harness multi-page-slab virt_to_slab fix LANDED (22cacce)**: the
    d.3 edge probe (freeing a 2nd-page object of an o1 slab) SIGSEGV'd
    the harness — the pfn-table keys the slab at the HEAD pfn only;
    virt_to_slab(2nd-page pfn) → NULL → can_free_to_pcs(NULL) →
    slab->h_nid deref. The mirror's find_by_addr (slab.rs:389) checks
    the pfn range [base_pfn, base_pfn+(1<<order)) — the harness was the
    gap, not the mirror. Fix: harness_cover_table (per-pfn → head pfn;
    cover_init all-uncovered; alloc_frozen registers head..head+pages;
    virt_to_slab via the cover map; slab_table stays head-keyed so the
    L-dump doesn't double-print). Backward-compatible (existing corpus
    = head-page frees). A×18 F×18 probe passes; run.sh DIFF-PASS
    maintained.
    **of6 (sheaf-capacity crossing) LANDED 2026-12-17 (d.3 open item)**:
    kmalloc-512 (sheaf_capacity 28): A×30 (alloc beyond cap — the
    refill spans the o1 2000-2010 + the o0 fallback 3000-3005) + F×30
    (the 29th/30th free hit pcs->main->size == capacity →
    __pcs_replace_full_main — the capacity boundary, slub.c:3042). The
    partial slab 3005 (free-side residue) + conservation Q 21 2 0. The
    multi-page virt_to_slab fix unblocks the o1 2nd-page frees. Pins:
    V 110592 (86016 + 6 refill slabs); L 114 (93 + 21); N 287 (7×41);
    O 98 (38 + 60). run.sh END-TO-END DIFF-PASS (513 dump lines /
    7 scenarios). Battery re-green: slub 97, buddy 118, no_std clean,
    clippy slub 0, check clean.
    **partial-list edge INVESTIGATED + RECORDED (the grammar
    limitation, design §3.14 d.3)**: the slow-free path (`__slab_free`
    → add_partial) + the consumption path (get_from_partial during
    refill) require sheaf-full AND replace-fail (sheaf-memory
    exhaustion) — can_free_to_pcs = !pfmemalloc (always true, NUMA
    off), free_to_pcs false only when main_size == capacity AND
    __pcs_replace_full_main fails (free.rs:145-215). The single-CPU
    grammar (S/B/I/A/F) doesn't reach it (the sheaf absorbs all frees;
    the A×30 F×30 A×30 probes confirm the partial slab is never
    consumed). The partial-list DISCIPLINE IS covered: of6's slab 3005
    (partial creation) + the init adds. The slow-free forcing
    (sheaf-memory exhaustion) recorded for M-B.13f (the bulk-free
    family may exercise it).
    **M-B.13e DESIGN ANALYSIS LANDED 2026-12-17 (design §3.15)**: the
    payload integration + the boot matrix x8. The integration pattern
    (the init_chain_tests run_chain template): kmem_cache_init(state,
    model, zonelist, cfg, banner) over the payload's SEEDED buddy
    model (MB11_ALLOC_MODEL, BuddyAllocModel<{1024}>; slub is generic
    over CAP → instantiates at 1024). Constraints: (1) SlubState
    ~470 KB .bss (NOLOAD — memory cost, the 256 MB min config absorbs
    it; a .bss static for the single-shot boot); (2) THE OPEN RISK —
    the boot stack 16 KiB (peak post-M-B.11b 4496 B) vs the DEEP init
    chain (the tests' 8 MB worker stack = a debug artifact; the Rust
    release stack usage UNMEASURED — a dedicated .bss stack if it
    exceeds the ~12 KiB headroom); (3) the banner "SLUB: HWalign=64,
    Order=0-3, MinObjects=0, CPUs=4, Nodes=1" (config-independent);
    (4) the boot matrix x8 = 4 sizes (256/512/2048/4096) x 2 modes
    (reg strict + flag meminfo). Decomposition: e.1 design (this),
    e.2 payload integration (dep + wiring + banner + stack
    measurement), e.3 boot matrix x8.
    **M-B.13e.2 (payload integration) LANDED 2026-12-17 — SMOKE-VERIFIED
    at 2048**: the slub dep + the MB11_ALLOC_MODEL → kmem_cache_init
    wiring + the banner emission. kernel-x86_64: the MB13E_SLUB_STATE
    .bss static (~470 KB, SlubState::new const-init) + Mb13eBannerBuf
    (the fmt::Write stack capture) + mb13e_slub_init (the zonelist from
    the Mb9ZoneModel — the zones with memory descending; the OrderConfig
    from the slub constants; the banner via record()) + the
    panic_model_slub_init_fail sentinel. The call site: after
    mb11_buddy_free_path + before mb12/Memory: (the golden SLUB 0.079
    < Memory: 0.626). THE GATE: the memory subsystem (mb9...Memory:) is
    ferrinux.meminfo-gated — the reg boots emit only the protocol subset
    (SLUB gated); the flag boots emit the memory subsystem.
    VERIFICATION (2048): (1) cargo check clean (the 470 KB const-init
    compiles); (2) the image builds (payload 47600 B, .bss NOLOAD
    excluded); (3) reg strict compare_boot DIFF-PASS (the SLUB gated —
    the reg log unchanged); (4) flag check_meminfo DIFF-PASS (total +
    invariant available+reserved==total hold — 2094448+2180==2096628;
    the reserved grew via the SlubState .bss, expected); (5) flag
    check_zonemap DIFF-PASS; (6) **the SLUB banner** "SLUB: HWalign=64,
    Order=0-3, MinObjects=0, CPUs=4, Nodes=1" — the body byte-exact vs
    the golden (ts=0 slice invariant); (7) **THE STACK FITS** — the init
    chain ran on the 16 KiB boot stack without overflow (no panic, the
    banner + Memory: emitted after — the canary/dedicated-stack
    fallback NOT needed; the chain depth is config-independent).
    **M-B.13e.3 (the boot matrix x8) LANDED 2026-12-17 — ALL DIFF-PASS**:
    the 4 sizes (256/512/2048/4096) x 2 modes (reg strict compare_boot +
    flag check_meminfo/check_zonemap) — the image 4cd1e485... (the
    M-B.13e build). ALL 8 boots DIFF-PASS. **The SLUB banner** "SLUB:
    HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1" — config-
    INDEPENDENT (identical at all 4 sizes, body byte-exact vs the
    golden; ts=0 the slice invariant). **THE STACK FITS at ALL sizes** —
    the init chain ran on the 16 KiB boot stack without overflow (no
    panic; the banner + Memory: emitted after) — the canary/dedicated-
    stack fallback NOT needed (the chain depth is config-independent).
    The Memory: invariant holds at all sizes (the reserved grew via the
    SlubState .bss, image-specific/expected §3.4). Evidence
    docs/evidence/mb13e-boot-matrix-20261217/ (the summary + the 8 boot
    logs). **M-B.13e COMPLETE** (the payload SLUB integration + the boot
    matrix).
    **M-B.13f DESIGN ANALYSIS LANDED 2026-12-17 (design §3.16)**: the
    consumers (vfs_caches_init — the dentry/inode/files/... caches) +
    the deferred family (the bulk-free APIs, kfree_nolock, the
    hotremove teardown, the rcu batching, slab_ksize) + the slab merging
    (SLAB_MERGE_DEFAULT=y). The create/merge path (the consumer API —
    NOT yet in the mirror): __kmem_cache_create_args (slab_common.c:
    318) → create_cache (:232) → find_mergeable (:194 — the merging) →
    slab_unmergeable (:155) → do_kmem_cache_create (slub.c:8815). The
    slub crate has the boot/kmalloc creation + kmem_cache_alloc/free but
    NO kmem_cache_create. Decomposition: f.1 design (this), f.2 the
    kmem_cache_create path (the foundation), f.3 the consumers
    (vfs_caches_init), f.4 the deferred family. The open items: (i) the
    reference-defconfig struct sizes; (ii) the slab merging observability;
    (iii) the bulk-free corpus; (iv) the kfree_nolock/hotremove/rcu
    reachability; (v) KMEM_CACHE_USERCOPY.
    **M-B.13f.2a (the kmem_cache_create path — the mirror) LANDED
    2026-12-17 — IMPLEMENTED + UNIT-TESTED**: the consumer-facing cache
    creation API + the slab merging in the slub crate (rust/slub/src/
    create.rs). The refcount field on KmemCache (create_boot_cache -1 /
    create_kmalloc_cache +1 / the alias ++ / slab_unmergeable refcount<0)
    + the create/merge path: kmem_cache_create (__kmem_cache_create_args
    — slab_common.c:318) → __kmem_cache_alias (:266 — find_mergeable
    :194 the reverse slab_caches walk, oldest→newest = registry ids 2..
    len ascending) → create_cache (:232 — desc_zalloc + the geometry +
    do_kmem_cache_create_tail + refcount=1). The merge masks (the
    reference-config evaluation): SLAB_NEVER_MERGE 0x1E87, SLAB_MERGE_
    SAME 0x4060, SLAB_FLAGS_PERMITTED 0x7FFF; slab_nomerge=false (SLAB_
    MERGE_DEFAULT=y); the sanity check no-op (DEBUG_VM unset). 8 unit
    tests (the masks + the unmergeability gates + the merge walk + the
    alias adjustments — the hand-derived). VERIFICATION: cargo test slub
    105 pass (the existing 97 + the 8 create); clippy slub clean; the
    existing oracle differential STILL DIFF-PASS (513 lines — the
    refcount is inert to the Q/L/V/N/O dumps).
    **M-B.13f.2b (the create-path oracle differential) LANDED 2026-12-17
    — DIFF-PASS**: the SLAB_DEBUG_FLAGS reconciled with the frozen
    baseline (the harness omitted SLAB_TRACE — slab.h:492 includes it;
    the create-path SLAB_NEVER_MERGE references it). The create/merge
    fragments extracted (calculate_alignment/slab_unmergeable/
    slab_args_unmergeable/find_mergeable/create_cache/__kmem_cache_alias/
    __kmem_cache_create_args — slab_common.c) + the harness masks
    (SLAB_NEVER_MERGE/MERGE_SAME/PERMITTED) + the stubs (slab_nomerge/
    slab_mutex/kstrdup_const/static_branch_enable/sysfs_slab_alias/
    kmem_cache_sanity_check) + list_for_each_entry_reverse + the C record
    (parse + dispatch → __kmem_cache_create_args). The scenarios: cm1
    (bar 64 merges with kmalloc-64 — the reverse walk; no new cache) +
    cm2 (foo 100 — no merge candidate; the descriptor + the new cache).
    The mirror side (slub_init_oracle_dump.rs): the C record →
    slub::create::kmem_cache_create + the pins updated (V 86016 ×6, L
    147, N 370, the foo/bar observables). VERIFICATION: the oracle
    differential DIFF-PASS (633 dump lines — the 9-scenario corpus);
    cargo test slub 105 pass; clippy clean. M-B.13f.2 COMPLETE (the
    kmem_cache_create path — mirror + oracle differential).
    **M-B.13f.3 open item (i) RESOLVED 2026-12-17 — the reference-
    defconfig consumer struct sizes**: the standalone probe compile
    against the reference build headers, WITH the kernel's layout-
    critical `-fms-extensions` flag (the MS anonymous-struct extension
    the kernel relies on for the `struct __filename_head;` embedding in
    `struct filename`; WITHOUT it the probe mis-parses — caught by the
    fs.h:2465 `sizeof(struct filename) % 64` static_assert failing). The
    probe sizes cross-checked against the reference vmlinux disassembly
    (the create-call size immediates) — ALL AGREE: filename=192
    (names_cache), dentry=192 (disasm 0xc0), inode=544, file=176
    (disasm 0xb0), backing_file=200 (disasm 0xc8), dquot=200, mount=376
    (disasm 0x178), bdev_inode=1496 (disasm 0x5d8; block_device=952).
    files_struct=704 is fork_init (NOT vfs_caches_init — out of f.3
    scope). The vfs_caches_init consumer set (dcache.c:3561):
    filename/dcache/inode/files/files_maxfiles/dquot/mnt/bdev/chrdev
    (chrdev creates NO cache). Recorded in design §3.16 open item (i).
    **M-B.13f.3 (the consumers — vfs_caches_init) LANDED 2026-12-17
    — DIFF-PASS**: the 8 consumer caches (names_cache/dentry_cache/
    inode_cache/filp/bfilp/dquot/mnt_cache/bdev_cache — files_maxfiles/
    chrdev create NO cache) created at the reference-defconfig sizes via
    the f.2a kmem_cache_create path. The C record extended to 7 fields
    (name/size/flags_hex/align/ctor/use_freeptr/freeptr_offset — the
    KMEM_CACHE geometry; the harness marker ctor models inode/bdev's
    init_once). The MERGE observable (the design's f.3 target): dentry
    (192 RECLAIM_ACCOUNT → kmalloc-rcl-192), names_cache (192 →
    kmalloc-192), dquot (200 → HWCACHE_ALIGN grows it to 256 →
    kmalloc-rcl-256) MERGE (absent from slab_caches); inode_cache (ctor),
    filp/bfilp (TYPESAFE_BY_RCU → NEVER_MERGE), mnt_cache (376 — no
    candidate within 8 bytes), bdev_cache (ctor) are CREATED. Mirror
    TEST_CAP 64→128 (vs8 bdev = 87 seeds; the oracle buddy is unbounded
    FIFO, the mirror's a fixed array). VERIFICATION: the oracle
    differential DIFF-PASS (1113 dump lines — the 17-scenario corpus);
    cargo test slub 105 pass; clippy clean (the 12 warnings pre-existing
    in e820/). M-B.13f.3 COMPLETE.
    **M-B.13f.4 design analysis LANDED 2026-12-17** (design §3.16): open
    item (iv) RESOLVED — the reachability inventory. IN-SCOPE (oracle-
    verifiable): the BULK family (the consumer batch APIs) + slab_ksize/
    __ksize/ksize. OUT-OF-SLICE REACH (mechanism modeled, consumer
    external): kfree_nolock (NMI), __pcs_flush_all_cpu (slub_cpu_dead
    cpu-hotremove notifier), rcu_free_sheaf/rcu_free_slab (call_rcu/rcu
    subsystem). The BULK family structure line-verified (FREE:
    kmem_cache_free_bulk → free_to_pcs_bulk/__free_to_pcs_batch +
    slab_free_bulk/slab_free_freelist_hook; ALLOC: kmem_cache_alloc_bulk_
    noprof → alloc_from_pcs_bulk + __kmem_cache_alloc_bulk). Decomposition:
    f.4a (the BULK family — open item (iii) lands here) / f.4b (slab_ksize)
    / f.4c (the deferred-mechanism inventory).
    **M-B.13f.4a (the BULK family) LANDED 2026-12-17 — DIFF-PASS**:
    the consumer-facing batch APIs at the slice's single-threaded
    reductions. FREE (free.rs): __free_to_pcs_batch (slub.c:6377 — the
    gate/barn-dance/do_free batch push) + free_to_pcs_bulk (:6444 —
    the partitioning loop [the hooks ≡ true / can_free_to_pcs ≡ true →
    remote_nr ≡ 0 — recorded] + the batch loop + the batch-0
    __kmem_cache_free_bulk fallback) + slab_free_freelist_hook (:2753 —
    the reference-config reduction: the ≡true walk = the chain
    REVERSAL) + slab_free_bulk (:6622 — corpus-UNREACHABLE: every
    post-init cache has sheaves — the unit-test direct surface) +
    kmem_cache_free_bulk (:7333 — the sheaf/non-sheaf branches). ALLOC
    (sheaf.rs): alloc_from_pcs_bulk (:4886 — the spare/barn exchange +
    the LIFO tail-take loop) + __kmem_cache_alloc_bulk (:7530 — the
    refill_objects path + the partial free-back) + kmem_cache_alloc_bulk
    (:7580 — the pre-hook ≡ identity / kfence ≡ NULL / post-hook ≡ true
    reductions). ORACLE: the 8 frozen fragments (the anchor occurrence
    discipline — __kmem_cache_alloc_bulk #1 = the :7530 definition) +
    the G/H records (the bulk alloc/free — the O 'A'/'F' audit unchanged)
    + the __kfence_free/get_random_u32_below reduction stubs. CORPUS
    (open item iii — the d.2 bulk deferral lands): vb1 (the bulk cycle
    — the slow-path refill + the sheaf LIFO re-alloc: the tail-take
    idx 3,2,1,0) / vb2 (the bulk overflow — 70 > cap 28: the sheaf 28 +
    the __kmem_cache_free_bulk 42 split across the 6 vb2c slabs) / vb3
    (the multi-cache bulk — the kmalloc-64 partial collect + the vb3c
    new slab + the mixed single/bulk stack). The unmergeable sizes
    (300 — the nearest kmalloc ≥ 300 is 512, diff 212 ≥ 8) + the +8 o0
    seeds per vb scenario (the post-init new-slab demand — the FIFO
    head unchanged). VERIFICATION: the oracle differential DIFF-PASS
    (1515 dump lines — the 20-scenario corpus); cargo test slub 107
    pass (sf7 the bulk free family — the sheaf branch + the batch-0
    fallback + the hook-reversal non-sheaf branch; sf8 the bulk alloc
    family — the fast/slow paths + the buddy-exhaustion false);
    clippy clean. M-B.13f.4a COMPLETE.
    **M-B.13f.4b (slab_ksize/__ksize/ksize) LANDED 2026-12-17 —
    DIFF-PASS**: the size-query surface. Mirror (ksize.rs — new module):
    slab_ksize (slub.c:6728 — the RED_ZONE/POISON + KASAN +
    obj_exts branches dead for the reference config; TYPESAFE_BY_RCU/
    STORE_USER → inuse LIVE — the relocated-freeptr caches; else size)
    + __ksize (:6757 — the ZERO_SIZE_PTR gate + the PageLargeKmalloc
    back-off corpus-unreachable + the virt_to_slab fail-loud replacing
    the WARN_ON(!slab) fallback + skip_orig_size_check ≡ no-op) +
    ksize (:6794 — the ZERO_OR_NULL gate + kasan_check_byte ≡ true +
    kfence_ksize ≡ 0 → __ksize). ORACLE: the 3 frozen fragments +
    the harness stubs (obj_exts_in_object slab.h:742 verbatim /
    PageLargeKmalloc ≡ false — evaluated every __ksize call /
    large_kmalloc_size fail-loud / page_size / skip_orig_size_check
    ≡ no-op / kasan_check_byte ≡ true / kfence_ksize ≡ 0 / the
    SLAB_KASAN UNUSED define) + the K record (ksize on the stack TOP
    count — PEEK; the Z record "Z <name> <offset> <size>" in peek
    order). CORPUS: vk1 (the kmalloc-64 → 64 + the vk1c 304 stride →
    304 — the s->size branch) / vk2 (the vk2c 128 TYPESAFE_BY_RCU →
    128 — the inuse branch: size 136, inuse 128 — the distinction
    observable). The of1 idx-8 O-count pin 4 → 5 (the vk1 A×3 first
    take — the drift caught by the differential). VERIFICATION: the
    oracle differential DIFF-PASS (1670 dump lines — the 22-scenario
    corpus); cargo test slub 108 pass (sf9 the ksize surface — both
    branches + the gates); clippy clean. M-B.13f.4b COMPLETE.
    **M-B.13f.4c (the deferred-mechanism inventory) LANDED 2026-12-17**:
    the line-verified reachability inventory (free.rs header + the
    sheaf_flush_main doc; design §3.16). (1) kfree_nolock (slub.c:
    6903-6960 — the kasan hooks + can_free_to_pcs && free_to_pcs
    (allow_spin=false) fast + defer_free :6557-6568 — the llist +
    irq_work; the NMI consumer out of slice). (2) pcs_flush_all
    (slub.c:3048-3073 — sheaf_flush_main's caller :3072 ←
    slub_flush_work_fn :4067-4074 ← flush_all_cpus_locked :4077-4105 —
    the workqueue/sysfs path; out of slice). (3) __pcs_flush_all_cpu
    (slub.c:3075-3093 — sheaf_flush_unused(main) + the spare flush/
    free + the rcu_free call_rcu; ONLY from slub_cpu_dead :4255-4266 —
    the cpuhp CPUHP_SLUB_DEAD notifier :8796-8797; no cpu hotplug in
    the slice). (4) the rcu sheaf batching (rcu_free_sheaf :6121-6176 /
    rcu_free_sheaf_nobarn :3024-3037 / rcu_free_slab :3548-3553 /
    __rcu_free_sheaf_prepare :2996 — the call_rcu callbacks; rcu_free
    stays SHEAF_NONE — the field modeled for fidelity). CORRECTION:
    the prior citation attributed sheaf_flush_main's caller to
    __pcs_flush_all_cpu — the line-verified caller is pcs_flush_all
    (:3072; __pcs_flush_all_cpu :3082/:3084 calls sheaf_flush_unused).
    The rustdoc gate: the f.4a/f.4b doc brackets fixed (the remaining
    7 unresolved-link warnings pre-existing). M-B.13f.4 COMPLETE
    (f.4a/f.4b/f.4c).
    **M-B.13f open item (v) RESOLVED 2026-12-17 — the
    KMEM_CACHE_USERCOPY reachability record** (design §3.16; the
    line-verified mechanism inventory; the mirror reductions already
    recorded at boot.rs:113/cache.rs:122/create.rs:13): KMEM_CACHE_
    USERCOPY (slab.h:506-512 — args.useroffset/usersize) → the
    unmergeable branches DEAD (slab_args_unmergeable slab_common.c:
    185 — HARDENED_USERCOPY unset; slab_unmergeable :164 — compiled
    out) + the fail-closed zeroing (:369-374 — usersize = useroffset =
    0; s->usersize slub.c:8832 stores 0). The mirror's KmemCacheArgs
    carries no useroffset/usersize (the zeroing guarantees the
    observability-equivalence). The consumer (the usercopy whitelist
    enforcement) implements the reach when HARDENED_USERCOPY lands.
    (iii) LANDED f.4a; (iv) LANDED f.4c. ALL §3.16 open items
    RESOLVED — M-B.13f COMPLETE.
    **M-B.13 CLOSE-OUT LANDED 2026-12-17 — the SLUB slice COMPLETE**:
    the f-family evidence summary (design §3.16 close-out record):
    f.2 (create/merge — DIFF-PASS 633) + f.3 (vfs_caches_init
    consumers — DIFF-PASS 1113) + f.4a (BULK family — DIFF-PASS 1515)
    + f.4b (size-query — DIFF-PASS 1670) + f.4c (deferred-mechanism
    inventory — line-verified) + open items (i)-(v) ALL RESOLVED. The
    cumulative oracle corpus: 22 scenarios / 1670 dump lines
    byte-identical; the slub crate 108 unit tests; clippy/rustdoc at
    baseline. The slice's SLUB surface (init chain + alloc/free +
    create/merge + consumers + bulk/size APIs) complete against the
    frozen baseline.
    **M-B.14a (the vfs-caches-early design analysis) LANDED 2026-12-17
    (design §3.17)**: the D18 trigger — the Dentry/Inode-cache hash
    prints (golden m2048: 262144/order 9/2097152/linear @ 0.063086 +
    131072/order 8/1048576/linear @ 0.063349). The boot chain:
    mm_core_init_early (main.c:1023 — calc_nr_kernel_pages :1856 —
    the sizing input) → setup_per_cpu_areas (:1031 — the percpu print
    — NOT M-B.14 scope) → vfs_caches_init_early (:1059 — dcache_init_
    early dcache.c:3494-3516 scale 13 + inode_init_early inode.c:
    2654-2672 scale 14 — HASH_EARLY|HASH_ZERO) → mm_core_init (:1062
    — the zonelist cluster). alloc_large_system_hash (mm_init.c:
    2307-2407): the auto-sizing (nr_kernel_pages → round_up 256 →
    the scale shift >>1/>>2 → pow2 → max = nr_all_pages×32 → the
    memblock_alloc(size, 64) — linear). The golden derivation (m2048):
    nr_kernel_pages ∈ (261888, 524288] → 2^18/2^17 ✓. The side
    effects: the +3MB memblock reservation (the reported figures —
    DECISION: model it — the chain fidelity). M-B.14c DECISION: NO
    C-oracle leg (the arithmetic hand-derivable + the golden anchor —
    the M-B.10 precedent; re-verify if a mismatch appears).
    **M-B.14b (the vfs-caches-early payload integration + the boot
    matrix ×8) LANDED 2026-12-17** (evidence
    docs/evidence/mb14-vfs-caches-early-20261217/): `mb14_vfs_caches_
    early` at the payload position (after the mb9 zone cluster, before
    the mb10 zonelist cluster — the golden order Initmem/unavailable →
    Dentry/Inode → zonelists verified in the flag-2048 capture) +
    `mb14_nr_kernel_pages` (calc_nr_kernel_pages over FreeRangeWalk —
    nr_all ≡ nr_kernel) + `mb14_hash_sizing` (alloc_large_system_hash
    auto-sizing: round_up 256 → the adapt loop (never iterates — ≤
    2^20 < 16M) → the scale shift >>1/>>2 → the low floor → pow2 →
    max = nr_all×32 → the clamps → ilog2 → size = 8 << log2qty) +
    `mb14_get_order`/`mb14_roundup_pow_of_two`/`mb14_ilog2`. The
    memblock_alloc side effect modeled (the §3.17 DECISION — alloc_
    range top-down + the reserved-list growth +3MB). The hand-derived
    pins ×4 (the M-B.10 pattern — derived FIRST from the zonelist
    Total-pages figures): m256 32768/16384 + m512 65536/32768 + m2048
    262144/131072 + m4096 524288/262144 — ALL byte-exact vs the
    goldens (the m2048 golden anchor ✓). The boot matrix ×8: reg ×4
    compare_boot.py strict DIFF-PASS + flag ×4 check_meminfo/check_
    zonemap DIFF-PASS; 8/8 RAN-TO-END; 0 panic markers; reg ×4 emit 0
    hash lines (the gate discipline); the Memory: reserved delta +
    3584K = the hash 3072K + the image growth ~512K (decomposed; the
    available+reserved == total identity holds). clippy: the two
    manual_div_ceil warnings fixed (div_ceil — the buddy idiom); 8
    pre-existing remain. Image sha256 42b0b917…3a95.
    **M-B.15a (the percpu window design analysis) LANDED 2026-12-17
    (design §3.18)**: the setup_per_cpu_areas window (init/main.c:
    1031 — between mm_core_init_early :1023 and vfs_caches_init_early
    :1059). The two golden prints mapped + the sizing arithmetic FULLY
    reconstructed (percpu.c:2836-2931): reserved_size = PERCPU_MODULE_
    RESERVE = 8192; dyn_size (in) = 8192+28672-8192 = 28672; static_
    size = the kernel binary's .data..percpu section = 176920 (VERIFIED
    readelf/nm — 0x2b318); size_sum = PFN_ALIGN(213784) = 217088 = 53
    pages; dyn_size (out) = 31976; unit_size = 2 MiB / upa 4 = 524288.
    GOLDEN VERIFICATION: 53/s176920/r8192/d31976/u524288 — ALL five
    reconstructed exactly. **THE SCOPE CONSTRAINT (the decisive
    finding)**: static_size (176920) is IMAGE-SPECIFIC (the reference
    kernel's percpu variables); the Ferrinux boot payload has NO
    .data..percpu section (it does not invoke setup_per_cpu_areas) —
    the percpu Embedded print CANNOT be byte-exactly reproduced by the
    boot-slice payload (the same class as the Memory: figure §3.4 —
    image-specific, reported-not-required). DECISION: **DEFER the
    percpu window** (print reproduction + mechanism modeling) — tracked
    as a later-phase item (dependency-ordered; reproducible only when
    the full kernel rewrite produces a percpu layout). The memory
    slice's boot-print window is otherwise COMPLETE (e820 → memblock →
    zones → zonelists → buddy → SLUB → Dentry/Inode → Memory:); the
    two other unmodeled early prints (Kernel command line @ 0.061591 —
    cmdline protocol; printk: log buffer @ 0.062690 — printk init) are
    OUT of the memory-slice scope (later slices).
    **M-B.16a (the page-tables/VM slice design analysis) LANDED
    2026-12-17 (design §3.19)**: the mm_core_init tail AFTER the
    Memory: emit (mm_init.c:2670-2690). CHAIN MAPPED: kmem_cache_init
    (:2670 — already modeled mb13e) → ptlock_cache_init (:2677, mm/
    memory.c:7803 — kmem_cache_create "page->ptl") → pgtable_cache_init
    (:2678 — **WEAK NO-OP on x86**, init/main.c:803; only
    powerpc/arm64/sparc/riscv/sh override — resolves the "definition
    elusive in mm/*.c" recon: there IS no x86 definition) →
    debug_objects_mem_init (:2679 — CONFIG_DEBUG_OBJECTS unset → no-op)
    → vmalloc_init (:2680, mm/vmalloc.c:5529 — THE VM CORE: vmap_area
    cache + nodes + free space) → init_espfix_bsp (:2685) → pti_init
    (:2687 — no-op w/o X86_FEATURE_PTI) → mm_cache_init (:2689 — task
    model, DEFER Phase 3.3+) → execmem_init (:2690 — modules, DEFER).
    x86 init_mem_mapping (arch/x86/mm/init.c:758 — direct physical
    mapping) runs in setup_arch BEFORE Memory: — the payload's boot
    page tables (2MiB/4GiB) already cover it (recorded covered). The
    SLUB-crate API verified (kmem_cache_create, create.rs:343;
    KMEM_CACHE macro slab.h:496). PLACEMENT: the new window lands at
    the END of mb5c_memory_accounting after the Memory: emit, flag-
    gated like mb13e/mb12 (reg ×4 regression gate holds); SILENT
    mechanism → no new output → boot matrix stays green; verification
    = host unit tests + flag ×4 exercise (no observable diff —
    recorded honestly). FIRST UNIT (M-B.16b): the head cache window —
    ptlock_cache_init + pgtable_cache_init no-op + debug_objects no-op.
    DECOMPOSITION: M-B.16b (head) → M-B.16c (vmalloc_init VM core) →
    M-B.16d (pti/espfix); mm_cache_init/execmem_init DEFER.
    **M-B.16b (the post-Memory: head cache window) LANDED 2026-12-17
    (design §3.19; evidence docs/evidence/mb16-pgtable-head-20261217/)**:
    `mb16_pgtable_head_window` at the mb5c tail (after the Memory: emit
    — the mm_core_init tail order :2677-2679 follow mem_init :2669),
    flag-gated (the reg ×4 strict-protocol gate holds). ptlock_cache_init
    (mm/memory.c:7803 — kmem_cache_create "page->ptl", object_size =
    sizeof(spinlock_t) = 4 on x86_64 defconfig: !DEBUG_SPINLOCK/
    !DEBUG_LOCK_ALLOC → raw_spinlock = arch_spinlock_t qspinlock union
    4 bytes) over the mb13e-initialized SLUB state; SLAB_PANIC → fail-
    loud. pgtable_cache_init (:2678) WEAK NO-OP on x86 (init/main.c:803)
    + debug_objects_mem_init (:2679) no-op (DEBUG_OBJECTS unset) —
    recorded. SILENT (no new output — the golden emits nothing between
    Memory: and devtmpfs). Boot matrix ×8: reg ×4 compare_boot strict
    DIFF-PASS + flag ×4 check_meminfo/check_zonemap DIFF-PASS; 8/8 RAN-
    TO-END (qemu_exit=99); 0 panic markers (the window ran silently —
    kmem_cache_create succeeded); clippy 8 pre-existing warnings (none
    in the new code). The Memory: reserved delta +4K vs M-B.14b = the
    image growth (§3.4 class; the ptlock cache allocates from buddy, not
    memblock); the identity available+reserved == total holds. Image
    sha256 991fd452…ebab2d.
    **M-B.16c (the vmalloc_init head — the vmap_area cache) LANDED
    2026-12-17 (design §3.19; evidence docs/evidence/mb16c-vmalloc-area-
    cache-20261217/)**: `mb16c_vmalloc_init` at the mb5c tail (after
    mb16b — the :2680 vmalloc_init follows the :2677 ptlock), flag-
    gated, silent. vmap_area cache (KMEM_CACHE "vmap_area"): object_
    size = sizeof(struct vmap_area) = **72** (va_start 8 + va_end 8 +
    rb_node 24 + list 16 + union 8 + flags 8; vmalloc.h:71-89), align =
    __alignof__ = **8** (the KMEM_CACHE .align — distinct from ptlock
    align 0); SLAB_PANIC → fail-loud. THE REST OF vmalloc_init DEFERRED
    (blocked on the Phase 3.2 primitives): vmap_init_nodes (kmalloc_objs
    — not in the crate), vmap_init_free_space (rbtree), per-cpu vbq/
    vfree (spinlock/workqueue/xarray), the shrinker. Boot matrix ×8:
    reg ×4 compare_boot strict DIFF-PASS + flag ×4 check_meminfo/
    check_zonemap DIFF-PASS; 8/8 RAN-TO-END; 0 panic markers; clippy 8
    pre-existing (none new). The Memory: figures STABLE vs M-B.16b
    (2091372K/5256K — the code fit within the K granularity); the
    identity holds. Image sha256 639c73c9…bb682.
    **THE PAGE-TABLES/VM SLICE MODELABLE CONTENT IS EXHAUSTED**: the
    post-Memory: chain's modelable pieces with current primitives are
    the ptlock cache (M-B.16b) + the vmap_area cache (M-B.16c); the
    rest of vmalloc_init (nodes/free-space/per-cpu/shrinker) is blocked
    on the concurrency/data-structure primitives, pti_init/init_espfix_
    bsp are no-ops under QEMU (no X86_FEATURE_PTI), mm_cache_init
    (task model) + execmem_init (modules) are deferred to later phases.
    The dependency analysis (PLAN item 1 → item 2) says the next unit
    is Phase 3.2 (interrupts/timers → concurrency primitives — atomics,
    locking, RCU semantics), which UNLOCKS the rest of vmalloc_init +
    the bulk of the kernel's mechanisms.
    **M-B.17a (the Phase 3.2 concurrency-primitives slice design
    analysis) LANDED 2026-12-17 (docs/design/concurrency-slice.md — a
    NEW design note per the slice rule)**: the slice scope (PLAN item
    2 concurrency half; the IDT bridge stays deferred to the first
    exception-safe unit). The landscape gauged (qspinlock core ~817 LOC
    — qspinlock.c 432 + qspinlock.h 201 + asm-generic/qspinlock.h 184;
    spinlock.h 701 + spinlock.c 458; atomic.h 84 + barrier.h 306). The
    DEFCONFIG REDUCTION: !DEBUG_LOCK_ALLOC → no lockdep; !DEBUG_SPINLOCK
    → no magic/owner (raw_spinlock = arch_spinlock_t); !PREEMPT_RT →
    spinlock_t = raw_spinlock. The x86 spinlock IS the generic
    qspinlock (asm/spinlock.h:26). DEPENDENCY ORDER: atomics (Rust
    core::sync::atomic — used directly, decision (iv)) → **spinlock
    (M-B.17, THE FIRST SUB-UNIT — rust/spinlock crate, the qspinlock
    core + host tests)** → mutex/rwlock → RCU. The vmalloc_init
    integration trigger spans M-B.17 (spinlock) + the data-structure
    (rbtree/xarray) / workqueue / kmalloc_objs primitives (later) — the
    slice does NOT complete vmalloc_init alone. Verification: host
    tests + (if feasible) a C oracle (invariants, not traces — PLAN §5)
    + the payload regression gate. DECOMPOSITION: M-B.17a (this) →
    M-B.17b (rust/spinlock crate) → M-B.17c (payload integration hook).
    **M-B.17b increment 1 (the rust/spinlock crate scaffold — qspinlock
    layout + constants + FAST PATH) LANDED 2026-12-17**: the new crate
    rust/spinlock (no_std lib + workspace member; host integration
    tests). The COMPLETE bitfield layout (qspinlock_types.h:46-92 —
    NR_CPUS=64 < 16K: locked byte 0-7, pending byte 8-15, tail idx
    16-17, tail cpu 18-31; _Q_LOCKED_VAL=1, _Q_PENDING_VAL=0x100,
    _Q_TAIL_MASK=0xFFF0000) + the FAST PATH (asm-generic/qspinlock.h:
    46-162 — queued_spin_lock/unlock/trylock/is_locked/is_contended/
    value_unlocked over core::sync::atomic; the atomics bedrock used
    directly — design §4 decision (iv)). The unlock models the release
    byte-store as a release fetch_and clearing the locked byte (the
    recorded modelling decision — x86 TSO; observably equivalent). 6
    host unit tests PASS (the non-contended fast path) + clippy clean +
    the crate compiles for x86_64-unknown-none (the M-B.17c consumer
    target). **THE MCS SLOWPATH (qspinlock.c:152 — the queue/pending/
    tail queuing for multi-CPU contention) IS TRACKED AS INCREMENT 2**
    (the slowpath entry is fail-loud — unreachable single-threaded; the
    mission's no-placeholder rule applies to completion claims). NOT
    integrated into the payload yet (M-B.17c — gated on the data-
    structure/workqueue primitives for the vmalloc_init per-cpu
    consumer).
    **M-B.17b increment 2 (the MCS slowpath) BLOCKED on the per-cpu/SMP
    infrastructure (finding recorded — design concurrency-slice.md §8
    (vi))**: the slowpath queue path (qspinlock.c:234-348) is deeply
    tied to per-cpu/SMP the payload/crate lacks — `qnodes` (a
    `struct qnode __percpu` array), `this_cpu_ptr`/`per_cpu_ptr` (the
    per-cpu allocator), `smp_processor_id`, `decode_tail`/`grab_mcs_node`
    (per-cpu node lookup), `xchg_tail`, `arch_mcs_spin_lock_contended`,
    the `mcs_spinlock` struct. The defconfig reduction helps but does
    not remove the core dependency: PARAVIRT_SPINLOCKS unset → pv hooks
    compile out; LOCK_STAT unset → lockevent stats compile out; the
    per-cpu node allocator + smp_processor_id + MCS struct REMAIN. The
    per-cpu allocator (mm/percpu.c ~3200 LOC — M-B.15 covered the
    sizing/window; the ALLOCATOR mechanism is unbuilt) is the KEY
    PREREQUISITE for the slowpath (qnodes) + vmalloc_init's per-cpu
    vmap_block_queue + SMP generally. ALTERNATIVES: (a) host-side
    per-cpu representation — REJECTED (not faithful to per_cpu_ptr
    semantics); (b) defer the slowpath until the per-cpu allocator —
    CHOSEN (the fastpath covers single-threaded early boot).
    CONSEQUENCE: the spinlock crate is "fastpath complete (increment
    1); slowpath blocked on per-cpu (increment 2)".
    **M-B.18a (the per-cpu allocator slice scoping note) LANDED
    2026-12-17 (docs/design/percpu-slice.md — a NEW design note)**:
    the per-cpu ALLOCATOR MECHANISM slice (mm/percpu.c 3397 LOC —
    pcpu_embed_first_chunk + the per-cpu access + the offsets), the SMP/
    per-cpu prerequisite for the qspinlock slowpath (qnodes) +
    vmalloc_init vbq + SMP. DISTINCT from the M-B.15 percpu WINDOW
    (§3.18 — the boot print, image-specific, deferred): §3.18 covered
    the SIZING; this slice the ALLOCATOR. Foundation: the M-B.15 §3.18
    sizing (unit_size 524288, the unit-offset formula percpu.c:2650).
    The access mechanism verified (percpu.c:112-150 — __addr_to_pcpu_ptr
    /__pcpu_ptr_to_addr/pcpu_unit_offsets). FIRST SUB-UNIT direction:
    the per-cpu LAYOUT/OFFSET computation (the unit offsets from the
    M-B.15 sizing — bounded + testable vs the golden sizing figures
    53/s176920/r8192/d31976/u524288). The full allocator internals
    (pcpu_embed_first_chunk, chunk/slot management) are LATER sub-units
    (the 3397-LOC structure needs study — open item (i)). DECOMPOSITION
    (provisional): M-B.18a (this) → M-B.18b (the layout/offset
    computation) → M-B.18c+ (allocator internals).
    **M-B.18b (the per-cpu layout/offset computation — first sub-unit)
    LANDED 2026-12-17**: the new crate rust/percpu (no_std lib +
    workspace member; host integration tests). `PerCpuLayout::compute`
    mirrors the baseline group computation (percpu.c:2935-2950 —
    base_offset = group_start_unit * unit_size; cpu_map ascending;
    nr_units = roundup(count, upa)) + the offset computation (:2628-
    2660 — unit_map[cpu] = group_start_unit + i; unit_off[cpu] =
    base_offset + i*unit_size). The derived invariant unit_off[cpu] ==
    unit_map[cpu] * unit_size (tested). The payload case (4 cpus,
    single group, upa=4, unit_size=524288 — the M-B.15 §3.18 sizing /
    golden anchor u524288) → unit_off[cpu] = cpu*524288. 6 host unit
    tests PASS (payload single-group + golden sizing anchor + invariant
    + multi-group back-to-back + roundup + array bound) + clippy clean
    + the x86_64-unknown-none build.
    **M-B.18c (the per-cpu ACCESS offset) LANDED 2026-12-17**:
    `PerCpuLayout::per_cpu_offset(delta, cpu) = delta + unit_off[cpu]`
    (setup_percpu.c:163-165 — delta = pcpu_base_addr - __per_cpu_start;
    per_cpu_offset(cpu) = delta + pcpu_unit_offsets[cpu]) — the
    consumer-facing access offset (per_cpu_ptr(ptr, cpu) = ptr +
    per_cpu_offset(cpu); the qspinlock slowpath qnodes + vmalloc_init
    vbq consume it). 7 host unit tests PASS (the access offset vs the
    payload layout + delta=0 → unit_off) + clippy clean. The per-cpu
    foundational address-computation pieces (M-B.18b layout + M-B.18c
    access) are now landed.
    **M-B.18d (the allocator SIZING — pcpu_build_alloc_info) LANDED
    2026-12-17**: rust/percpu `build_alloc_info` mirrors the sizing
    (percpu.c:2836-2933 — size_sum = PFN_ALIGN(static+reserved+max
    (dyn, EARLY)); the max_upa while-loop; the upa wastage loop
    (wasted ≤ num_possible/3, allocs ≤ last_allocs); unit_size =
    alloc_size/upa) — the producer of the upa/unit_size that M-B.18b
    consumes (the inputs the crate previously took as parameters).
    10 host unit tests PASS (the M-B.15 §3.18 golden figures —
    size_sum 217088 = 53 pages, dyn 31976, upa 4, unit_size 524288
    — + the full sizing→layout→access pipeline) + clippy clean. The
    per-cpu layout pipeline is now complete: sizing (M-B.18d) →
    groups/offsets (M-B.18b) → access (M-B.18c).
    **M-B.18e (the consumer-facing ACCESS API) LANDED 2026-12-17**:
    rust/percpu `per_cpu_ptr(ptr, cpu)` = ptr + per_cpu_offset(cpu) +
    `this_cpu_ptr(ptr, delta, current_cpu)` (the qspinlock slowpath
    qnodes + vmalloc_init vbq access API). 11 host unit tests PASS (the
    address computation) + clippy clean. **The per-cpu slice's
    host-testable modelable content is COMPLETE**: the full pipeline
    sizing (M-B.18d) → groups/offsets (M-B.18b) → access offset
    (M-B.18c) → access API (M-B.18e), reproducing the M-B.15 §3.18
    golden figures. The remaining per-cpu pieces (pcpu_embed_first_chunk
    real allocation + chunk/slot management + delta/base_addr producer)
    are RUNTIME (need the real allocation addresses — not host-testable
    in the crate, design percpu-slice.md open item (i)); the consumers
    further need the concurrency primitives (spinlock/xarray/workqueue)
    + smp_processor_id.
    **M-B.19a (the kmalloc_objs primitive — the vmalloc_init unlock,
    first piece) LANDED 2026-12-17**: rust/slub src/sheaf.rs —
    `size_mul` (overflow.h:330-338 — the saturating product; the
    crate's u32 sizes saturate at u32::MAX, observably equivalent:
    SIZE_MAX and u32::MAX both exceed KMALLOC_MAX_CACHE_SIZE → the
    kmalloc fails on both sides — recorded at the function) +
    `kmalloc_objs` (slab.h:1136-1137 → __alloc_objs slab.h:1078-1092 —
    the PRODUCT through size_mul THEN kmalloc; the plain-kmalloc
    NUMA_NO_NODE default slub.c:5520; the consumer vmap_init_nodes
    mm/vmalloc.c:5472 — kmalloc_objs(*vn, n, GFP_NOWAIT)) delegating
    to kmalloc_charge. **Citation correction pre-landing**: __alloc_objs
    is slab.h:1078-1092 (the WIP doc had overflow.h:1087-1092 — wrong
    file; line-verified against the frozen tree). Pins: KM1 (size_mul —
    plain 8×8=64 / zero / exact-max 1×u32::MAX / 2^32 saturation /
    const context) + KM2 (kmalloc_objs — the zero boundary / the
    overflow → TooLarge(u32::MAX) / **the PRODUCT drives the decode**
    (128×4 = 512 → idx 9 — not idx 7 (128) nor idx 1 (size 4); the
    pin discriminates) / the success = the SH3 charging derivation
    (B bootstrap → replace gate → slow path → new_slab @300 → object 0;
    inuse 1 / on_partial / vmstat 4096) / the second call = the partial
    take (object 1 — no new slab, vmstat flat)). Battery: cargo test -p
    slub **110** (108 + KM1/KM2 — first-run pass, the SH3 derivation
    held); clippy slub **0** (the kmalloc_objs 8-arg allow matches the
    refill_objects sheaf.rs:1692 precedent); no_std x86_64-unknown-none
    compiles; fmt: the touched regions clean (the repo is hand-styled —
    pre-existing fmt noise out of scope); the oracle dump test green
    within the 110. Payload unchanged → boot matrix N/A (additive
    library surface). The vmalloc_init unlock continues: the next
    piece = the vmap_init_nodes payload integration (the struct
    vmap_node model — busy/lazy rb roots + list + spinlock per node).
    **M-B.19b.1 (the slub large-kmalloc path — ___kmalloc_large_node
    transcription) LANDED 2026-12-17** (design §3.19 M-B.19 note — the
    decomposition b.1/b.2/b.3): THE STRUCTURAL FINDING — the probe
    tools/reference/vmalloc_struct_sizes.sh (the M-B.13f.3 recipe;
    verbatim struct extraction from mm/vmalloc.c:936-975 with anchor
    verification + the compile-time _Static_asserts): sizeof(struct
    vmap_node) = **6272** (hand-verified: pool[256]×24 6144 + pool_lock
    4 + skip_populate 1 + pad 3 + rb_list busy/lazy 32+32 + purge_list
    16 + purge_work 32 + nr_purged 8) → the vmap_init_nodes product
    4×6272 = 25088 > KMALLOC_MAX_CACHE_SIZE 8192 → the baseline takes
    the **LARGE path** (slub.c:5482-5487 → ___kmalloc_large_node
    :5422-5450; get_order(25088) = 3). LANDED (sheaf.rs `kmalloc_large`
    + the kmalloc_charge rewire — KmallocChargeTooLarge RETIRED (the
    baseline has no such error — NULL is the outcome)): the order
    boundary guard (order > MAX_PAGE_ORDER → Ok(None) = the baseline
    NULL — no zone's free_area covers an order above the maximum; the
    vmap_init_nodes pr_err path :5477-5479 consumes it), the bug-mask
    guard FIRST (the baseline order of operations; GFP_NOWAIT = 0x2800
    — bits 11/13 ⊂ GFP_BITS_MASK, no DMA32/HIGHMEM → kmalloc_fix_flags
    DEAD for the consumer — pinned), __GFP_COMP (:5432 — decode-inert),
    the node boundary (the alloc_slab_page precedent: node ∉ {-1,0} →
    UnexpectedNode), the frozen convention recorded (page-ownership
    wrapper — selection-outcome-equivalent; the buddy model the
    authority), the zonelist walk + alloc_flags 0 (the alloc_slab_page
    convention), the success side: page_address ≡ base_pfn<<12 (the
    identity convention) + the vmstat UNCONDITIONAL unreclaimable
    +PAGE_SIZE<<order (:5441-5442 — no RECLAIMABLE decode) +
    __SetPageLargeKmalloc (slab.rs LargeKmallocTable — the
    (base_pfn, pages) range list CAP 16 fail-loud; the kfree/__ksize
    back-off consumers out of slice — the mechanism lands with the
    allocator; the SlabError LargeKmallocTableOverflow new). Pins:
    LP1 (the order-2 success @400 — the pcp pass-through D19 + the
    smallest-scan-up + the vmstat 16384 + the table range (400,4) +
    the conservation re-rmqueue None) / LP2 (the order boundary —
    KMALLOC_MAX_SIZE → order 10 == MAX allowed (the o10 hit @0x8000,
    vmstat 4194304) vs +1 → order 11 → Ok(None) + the table flat) /
    LP3 (THE CONSUMER PRODUCT — kmalloc_objs(6272, 4, GFP_NOWAIT) →
    25088 → order 3 @500 → the vmstat 32768 + the range (500,8);
    GFP_NOWAIT == 0x2800 + the bug-mask intersection 0 pinned) / LP4
    (the guards — SlabBugFlags(GFP_DMA32) + UnexpectedNode(1) + the
    table overflow). SH2 (8193 → Ok(None) — the o2-unseeded walk) +
    KM2 (the saturation → large → order 20 → Ok(None)) pins UPDATED to
    the large-path outcomes (all hand-derived first — first-run pass).
    Battery: cargo test -p slub **114** (sheaf 18); clippy slub 0;
    no_std compiles; check --all-targets clean; the payload compiles
    (the pre-existing asm-syntax warning only — the payload code
    unchanged; b.1 library-only → boot matrix N/A).
    **M-B.19b.2 (the rust/vmalloc crate — the vmap_node model + the
    vmap_init_nodes flow) LANDED 2026-12-17**: the new crate (no_std +
    forbid(unsafe) + workspace member; deps buddy/slub/spinlock).
    lib.rs: the constants (MAX_VA_SIZE_PAGES 256 :947 / VMALLOC_NODES_CAP
    128 = the clamp bound :5467 / SIZEOF_VMAP_NODE **6272** = the probe /
    VMAP_ZONE_SIZE 65536 = (1<<4)*PAGE_SIZE :5474 / PR_ERR_ALLOC_ARRAY
    verbatim :5478) + the model types (VmapPool head_init+len / RbList
    root+head_init+QSpinlock / VmapNode = the touched fields + the
    untouched static-zero record — skip_populate/purge_list/nr_purged;
    purge_work deferred to the purge unit) + VmapState (the globals
    :982-984 — allocated/alloc_addr/nr_vmap_nodes 1/vmap_zone_size **1**
    (the baseline literal, NOT PAGE_SIZE)/pr_err_count + the single/
    allocated storage conflation RECORDED + node()/addr_to_node_id
    (:993-996)/addr_to_node (:998-1001)/id_to_node (:1003-1006)) +
    `vmap_init_nodes` (the :5449-5500 transcription — the clamp :5467 /
    the n>1 gate :5469 / kmalloc_objs(6272, n, GFP_NOWAIT) :5472 → the
    success globals :5473-5476 / the None → pr_err record :5477-5479
    (the defaults PRESERVED) / the for_each_vmap_node init loop
    :5484-5499 — busy/lazy RB_ROOT+INIT_LIST_HEAD+spin_lock_init + the
    pool[i] ×256 + pool_lock). The reductions recorded at the module
    header (the per-cpu vbq loop :5542-5551 DEFERRED — the per-cpu
    runtime; the vmlist import :5560-5570 — the payload's vmlist ≡
    empty, recorded; vmap_init_free_space/vmap_initialized/shrinker
    :5577-5583 DEFERRED — the rbtree/shrinker primitives; RB_ROOT ≡
    static zero; INIT_LIST_HEAD = the head_init sentinel; spin_lock_init
    = QSpinlock::new). Pins VN1-VN7 (hand-derived — first-run pass):
    the n-gate (1/0 → no expansion + the defaults + the single init) /
    n=2 boundary (12544 → order 2 @400 + the slub side effects) / the
    payload n=4 (25088 → order 3 @500 + vmstat 32768 + range (500,8)) /
    the None → pr_err branch (the defaults preserved + the single
    init'd) / the clamp max (200 → 128 → 802816 → order 8 @0x1000 —
    the DISCRIMINATOR: unclamped 200 → order 9 → None; the o8 success
    proves the clamp) / the node mapping ((addr/zone)%nr boundaries +
    the default state) / the untouched static-zero fields. The harness
    stack: the 8 MB worker spawn (the init_chain_tests precedent —
    VmapState 532 KB + SlubState 489 KB + the model > the default test
    stack; NOT a baseline behavior point). Battery: cargo test -p
    vmalloc **7/7**; clippy vmalloc 0; no_std compiles; check
    --all-targets clean; slub 114 + buddy unaffected (no code changed
    outside the new crate + the workspace member list).
    **M-B.19b.3 (the payload integration + the boot matrix ×8) LANDED
    2026-12-17** (evidence docs/evidence/mb19b-vmalloc-nodes-20261217/):
    `mb19b_vmalloc_init` after mb16c (the :5558 call follows the :5540
    cache), flag-gated, SILENT on success; n = clamp(NR_CPU_IDS 4) →
    kmalloc_objs(6272, 4, GFP_NOWAIT) = 25088 → the LARGE path (order
    3) → the globals (zone 65536 / nr 4) + the init loop ×4. The
    MB19B_VMAP_STATE .bss static (~532 KB — `new_zero()` all-zero const
    init → .bss NOLOAD **nm-verified** (symbol 'b', 0x82020); the
    :983-984 defaults via the runtime `init_defaults()` — the M-B.12e
    precedent, the M-B.12d .data-bloat avoidance; the vmalloc lib
    additions new_zero/init_defaults ADDITIVE — new() unchanged; the
    VN8 pin: new_zero+init_defaults == new field-for-field; suite
    vmalloc 8/8). The pr_err branch emits via record() (the failure-
    path fidelity — 0 "Failed to allocate" lines ×8 = the success path
    all sizes); `panic_model_vmalloc_init_fail` sentinel (the Err =
    model-violation path). The clippy doc-list warning in the new code
    fixed pre-verification (the `+ ` line-start rephrased — the mb16c
    "8 pre-existing" standard holds; the doc-only rebuild changed the
    build timestamp → the matrix re-run against the committed image
    ffc9d6ba…89f7 — the record build-record-mb19b.json). **Boot matrix
    ×8 ALL DIFF-PASS**: reg ×4 compare_boot strict + flag ×4
    check_meminfo/check_zonemap; 8/8 RAN-TO-END (qemu_exit=99); 0
    panic markers; **THE STACK FITS at all sizes** (the vmap_init_nodes
    → kmalloc_large → get_page_from_freelist → rmqueue chain on the
    16 KiB boot stack — the mb13e depth class; no canary/dedicated-
    stack fallback needed). Memory: m2048 available 2090848K /
    reserved 5780K — the identity holds (2090848+5780 = 2096628 = the
    total); the reserved delta vs mb16c +524K ≈ the VmapState .bss
    520K + the code ~4K (§3.4 class; rwdata 477K STABLE = the
    pre-existing MB13E_SLUB_STATE .data placement — nm-verified, NOT
    this unit; bss 2025K = prior + 520K). The vmalloc_init unlock's
    further pieces (vmap_init_free_space rbtree / the per-cpu vbq loop /
    the shrinker / vmap_initialized) stay DEFERRED per the design note.
    **M-B.20a (the rbtree slice design analysis) LANDED 2026-12-17
    (docs/design/rbtree-slice.md — a NEW design note per the slice
    rule)**: the vmalloc free-space unlock (the M-B.19b stop point —
    vmap_init_free_space :5577 blocked on the rbtree primitive; the
    payload's vmlist ≡ empty reduces the flow to ONE zalloc + a single
    augmented insert of [1, ULONG_MAX) — the full mechanism lands
    faithfully per the no-stub rule). The landscape gauged (lib/
    rbtree.c 618 + rbtree.h 529 + rbtree_types.h 50 + rbtree_
    augmented.h 364 + the vmalloc wrapper family :1086-1530). The
    defconfig reductions (single-threaded BSP — rb_replace_node_rcu
    deferred; DEBUG_LIST unset; DEBUG_AUGMENT_PROPAGATE_CHECK = 0
    :890 compile-dead; the rb_erase_linked variant deferred — no
    consumer). The verification strategy: the hand-derived pins + the
    **C-oracle differential** (lib/rbtree.c is SELF-CONTAINED — the
    ideal oracle target: frozen fragments + host harness + the
    deterministic corpus + the invariants BST/black-height/max-
    augmentation + the mirror dump byte-diff — the M-B.11/13 pattern)
    + the payload boot matrix ×8 (flag-gated silent). The decomposition
    M-B.20b (core crate) → c (augmented layer) → d (oracle) → e
    (vmalloc wrapper + free-space flow) → f (payload + matrix). The
    5 open items recorded (the list_head coexistence scope — the
    coalescing needs real self-linking; the corpus shape; the rb_node
    model representation — the payload has no heap → index/identity-
    space addressing, open item (iii) the crux; the MAX callback
    shape; the postorder consumer inventory).
    **M-B.20b (the rust/rbtree core crate) LANDED 2026-12-17**: the
    new crate (no_std + forbid(unsafe) + workspace member; LEAF — no
    deps). **Open item (iii) RESOLVED — the node model**: the C pointer
    graph → the INDEX space (the slab index-space-freelist precedent):
    the node "address" = id<<2 (the C 8-aligned mirror — bit 1 clear,
    pc&~3 ≡ pc&!1); pc = addr(parent)|color (color = bit 0 — RB_RED 0
    /RB_BLACK 1, rbtree_augmented.h:191-192/__rb_color :197); children
    = addr|ADDR_NONE; NODE_NONE = u32::MAX>>2 = 0x3FFFFFFF (the
    round-trip id_of(addr(NONE)) == NONE — ADDR_NONE = 0xFFFFFFFC);
    RB_EMPTY_NODE/CLEAR (rbtree.h:31-34) ↔ pc == addr(id); the C
    rb_node** link slot ↔ the (parent, left) pair (the bijection —
    find_va_links :1206-1210: parent NULL ⟺ root slot). Topology in
    the crate's fixed array (CAP generic); the consumer payload
    consumer-side. Fail-loud bounds (C UB → panic). LANDED: the full
    core transcription — __rb_insert :84-224 (Case 1/2/3 both branches,
    the augment_rotate hook points = recorded no-ops — M-B.20c
    parameterizes), __rb_erase_augmented :244-344 (Case 1/2/3 + the
    dummy copy/propagate no-ops), ____rb_erase_color :226-407 (Case
    1-4 both branches — the C tmp1/sibling locals mirrored EXACTLY —
    the Case 3→4 tmp1 carry :327-328 was the first-pass transcription
    trap, caught + fixed pre-run), rb_erase :440-446, rb_next/prev
    :480-538, rb_first/last, rb_replace_node :541-555, the postorder
    family :580-617, the node-state primitives (clear/link/color/
    parent/set_parent{,_color}/set_black/change_child/rotate_set_
    parents), the inspection surface (peek/child). Pins RT0-RT10
    (11 — hand-derived FIRST from the C case diagrams): encoding +
    round-trip / single (root case :96-103) / two (black-parent break)
    / Case 1 uncle-red (the flips + the root re-black) / Case 2+3
    straight (the double rotation) / erase Case 1 red-leaf (the
    rebalance-NONE) + Case 2 sibling-flip / iteration (the climbs +
    the subtree descent + the EMPTY gate on a CLEARED node — the
    NULL-pointer input is UB, the model fails loud) / replace_node /
    postorder / node-state / the invariant suite (root-black + link
    consistency + no-red-red + uniform black height + BST in-order —
    checked after EVERY op over the increasing/decreasing/LCG-random
    sequences). The first-run failures were ALL test-harness space
    confusions (child() returns ids vs addr comparisons; the
    double-conversion walk hang; the fixture CAP overflow; the
    replace key-bookkeeping) — the library transcription was correct
    from the first run of the fixed harness. Battery: cargo test -p
    rbtree **11/11**; clippy rbtree 0; no_std compiles; check
    --all-targets clean. NEXT: **M-B.20c the augmented layer** (the
    rb_augment_callbacks {copy, rotate, propagate} — rbtree_
    augmented.h:29-30 — + RB_DECLARE_CALLBACKS/_MAX transcriptions +
    __rb_insert_augmented/__rb_erase_augmented parameterization; the
    vmalloc MAX shape — free_vmap_area_rb_augment_cb vmalloc.c:1086-
    1087) + the pins. Then the dependency web: the vmalloc free-space
    (M-B.20e/f) → vmap_initialized → the shrinker unit; xarray (the
    per-cpu vbq consumer); the concurrency primitives (mutex/rwlock/
    RCU); the qspinlock slowpath (M-B.17b increment 2) needs the
    runtime per-cpu. The percpu boot WINDOW remains deferred (design
    §3.18 — image-specific).
    **M-B.20c (the augment layer) LANDED 2026-12-17**: the
    `RbAugment` trait (the `rb_augment_callbacks` {copy, rotate,
    propagate} trio — rbtree_augmented.h:27-31 — as a trait over the
    consumer's payload store) + the `DummyAugment` inert shape (the C
    dummy_callbacks lib/rbtree.c:424-432); the hook points
    parameterized via the `rotate_hook` driver — the `augment_rotate`
    sites rbtree.c :161/:181/:205/:216 (insert) + :258/:326/:350/
    :362/:390/:403 (erase_color); the erase splice copy/propagate
    (rbtree_augmented.h :294/:320/:321/:342); `propagate_augmented`
    drives the MULTI `_propagate` (:102-111 — the vmalloc consumer
    augment_tree_propagate_from vmalloc.c:1401-1414). The
    children-passing convention recorded (the REPRESENTATION decision
    — the C callbacks read the children via the EMBEDDED rb_node
    :170-176; the split model passes them at the call sites — the
    semantics identical: the current structure at hook time, both C
    and model). **THE CORE BUG CAUGHT + FIXED (the insert loop —
    latent in the committed M-B.20b)**: the C reassigns `tmp =
    parent->rb_right` (:139/:195) BEFORE the Case 2 check so the
    Case 3 fallthrough links it (:176/:211 `/* == parent->rb_right
    */`); the first-pass transcription read `parent->right` into a
    separate local and left `tmp` = the uncle → the Case 2-skip path
    linked gparent->left to the uncle itself (subtree loss). RT10's
    sequences never exposed it (RT4 passed coincidentally); AT6's
    LCG (0xA1D7_0001) caught it (the black-height assertion — the
    tmp_repro minimized to the core fixture; both branches fixed to
    the C shape; the repro + instrumentation removed, 17/17 green).
    The M-B.20b "first-run correct" claim stands for the RT suite AS
    RUN; the defect was latent until AT6 — recorded honestly.
    **THE CITATION AUDIT**: every rbtree.c/rbtree_augmented.h/
    vmalloc.c range re-verified against the frozen source — 50 lib +
    19 test + 7 vmalloc citation fixes (the __rb_insert :84-220, the
    root case :94-102, the Case-1 flips :131/:132, the insert cases
    :140-164/:166-182 + the mirror :183-218, the erase cases
    :242-260/:261-291/:292-329/:330-351 + the mirror :354-364/
    :365-381/:382-393/:394-405, the tmp carry :327-328, the Case-4
    tmp1 gate :262, __rb_erase_augmented :244-344, rb_erase
    :440-446, the rb_next gate :484-485 + the descent :491-495, the
    macros :102-111/:112-119/:120-126/:144-152/:166-188, the
    constants :192-193, the accessors :204-226, the vmalloc contract
    :1263-1301/:1294/:1401-1414/:1428-1445/:1347-1372/:1374-1400 —
    zero code-behavior changes; the rbtree crate is not yet linked
    into the payload → no boot-matrix impact). This audit also
    corrected 5 drifted citations in the M-B.20b entry itself. Pins
    AT1-AT7 (AT5 inlined in AT1 — 6 test fns): the single insert +
    the zero/propagate consumer contract / Case 1 no-rotate + the
    partial propagate / the rotate hook copy / the erase Case 2
    splice (:294 + the rebalance-NONE + the propagate skip) / the
    worked example :1374-1400 (a/b/c — stabilize / leaf-only / root
    4--6) / the AT6 LCG sequences (the check after EVERY op — the
    DEBUG-check shape). Battery: cargo test -p rbtree **17/17**;
    clippy rbtree 0 (the two `+ `/list-doc traps fixed — the mb16c
    standard); no_std compiles; check --all-targets clean. NEXT:
    **M-B.20d the C-oracle differential** (lib/rbtree.c
    SELF-CONTAINED — the frozen fragments + the host harness + the
    deterministic corpus + the mirror dump — the M-B.11/13 pattern;
    then e (the vmalloc wrapper) → f (payload + matrix)).
    **M-B.20d (the C-oracle differential) LANDED 2026-12-17**:
    tools/oracle/rbtree-aug/ (the M-B.11/13 pattern; design §6) —
    **DIFF-PASS: 2136 dump lines identical** (evidence
    docs/evidence/mb20d-rbtree-aug-20261217/; run log: gcc 16.2.1 /
    cargo 1.99.1 / ref d88db0afbbce). generate_oracle.py: **45 frozen
    fragments** (the constants + the RB_DECLARE_CALLBACKS_MULTI
    :100-131/_CBACKS :144-152/_MAX :167-189 macros + rb_parent/
    RB_EMPTY_NODE/RB_CLEAR_NODE/rb_entry + rb_first/last/link_node +
    the rbtree.c core + the augmented inlines + va_size; provenance
    sha256 per fragment; the two occurrence selections recorded —
    rb_insert_augmented/rb_erase_augmented substring hits). The
    harness: the env stubs (the WRITE_ONCE typeof-cast shape — the
    naive *(addr)=(val) mis-types the core's every pointer write;
    found at build time, recorded) + the harness copies (rb_node/
    rb_root rbtree_types.h:5-18, rb_augment_callbacks :27-31,
    vmap_area vmalloc.h:71-89 subset — the list field OMITTED, M-B.20e
    open item (i)) + the MAX instantiation vmalloc.c:1086-1087
    verbatim; the fragment DEPENDENCY order is load-bearing (the
    definitions before the wrappers). Corpus: 9 scenarios (7 hand +
    2 LCG — open item (ii) RESOLVED: the two-family D22 precedent) —
    the hand family EVERY expected structure HAND-DERIVED first
    (worked-example a/b/c :1374-1400 / case1-partial AT2 /
    case23-straight AT3 — the Case 2-skip tmp site :139 /
    erase-splice AT4 / iteration-replace + the frozen
    rb_next_postorder :592-608 variant / erase-cases RT5 /
    empty-boundary); the LCG family = the AT6c stream (gen_corpus.py,
    seed 0xA1D7_0001, pre-generated + committed). The Rust side
    (rbtree_oracle_dump — the crate primitives + the consumer-contract
    mirror + the invariants after EVERY op): **matched byte-for-byte
    on the first full run** — the M-B.20b/c algorithm transcriptions
    needed NO change (the M-B.20c core fix predates this unit; the
    build-time defects were harness-side, recorded in the tool
    README). The sanity pins (the worked-example end state + the
    empty markers) pass. Battery: rbtree 17/17 + dump 1/1; clippy 0.
    No payload impact (the crate is not yet linked — M-B.20f gates
    the layering). NEXT: **M-B.20e the vmalloc wrapper** (find_va_
    links/__link_va/unlink_va/__merge_or_add/insert_vmap_area_
    augment + vmap_init_free_space — open item (i) the list model
    decides: the real self-linking list_head vs the sentinel + the
    sibling index; the coalescing corpus + the oracle leg).
    **M-B.20e.1 (the list model + the vmap_area wrapper family)
    LANDED 2026-12-17**: **OPEN ITEM (i) RESOLVED — the list model**:
    the minimal self-linking list (the kernel list.h semantics —
    __list_add :165-176 / list_add :189-193 / list_del_init :331-335 /
    INIT_LIST_HEAD self-link) over the id space — the LIST_HEAD
    sentinel = u32::MAX (distinct from every area id; the C's `next !=
    head` comparisons :1490/:1511); the area list nodes identified by
    the vmap_area id (the list_entry/container_of bijection); the
    __link_va head computation (:1272-1276 — left slot → the parent's
    list->prev; right → the parent; root → the caller's head) → the
    list ends up ASCENDING by va_start ("Address-sort this list"
    :1299 — derived + pinned VM3). The wrapper family transcribed
    (vmalloc.c): find_va_links :1198-1243 (the RANGE comparison —
    va_end <= va_start → left / va_start >= va_end → right / overlap →
    WARN + NULL; the from-slot variant), get_va_next_sibling :1245-
    1261, __link_va :1263-1301, __unlink_va :1319-1333, __merge_or_add
    :1458-1540 (the forward :1490-1502 / backward :1511-1533
    coalescing + the insert), merge_or_add_vmap_area{,_augment}
    :1542-1558, insert_vmap_area{,_augment} :1416-1445,
    augment_tree_propagate_from :1401-1414 (the DEBUG check
    compile-dead), vmap_init_free_space :5407-5447 (the vmlist gap loop
    + the final-gap branch — the parameter lands the full mechanism;
    the payload passes empty — design §5). The representation
    decisions recorded: subtree_max_size lives in the augment store
    (the callbacks sole writers — no payload-field duplication); the
    MAX scalar mirror (va_size :1071-1074 — sync at alloc + the merge
    field changes — the complete set for the family); kmem_cache_free
    = the LIFO free stack (the slub per-cpu reduction); the WARN
    outcomes RECORDED (the overlap counter + the unlink-empty guard —
    the C's control flow faithful); the zalloc exhaustion fail-loud
    (design §5 corpus-unreachable). Pins VM1-VM9 (hand-derived FIRST —
    the list order, the coalescing directions, the subtree values incl.
    the propagate-stops-at-root leaf persistence): the find_va_links
    placement/boundaries/overlap / the sibling slots / the list order +
    the head sentinels / the forward-only / backward-only / BOTH-sides
    coalescing (+ the unlink self-link + rb-clear) / the free-space
    single insert + the gap mechanism / the augment consistency + the
    non-augmented path / the WARN records. Battery: vmalloc **8 + 9
    ALL FIRST-RUN PASS**; rbtree 17 unaffected; clippy vmalloc 0 (the
    bool_assert trap fixed); no_std compiles; payload check clean (the
    rbtree dep joins the graph). Module header: the vmap_init_free_space
    deferral note updated (LANDED; vmap_initialized/shrinker remain).
    NEXT: **M-B.20e.2 the oracle leg** (the wrapper family + the list
    inlines extraction + the coalescing corpus + the mirror dump — the
    M-B.20d pattern extended; then f (payload + matrix)).
    **M-B.20e.2 (the va-wrapper oracle leg) LANDED 2026-12-17**:
    tools/oracle/va-wrapper/ (the rbtree-aug pattern extended — the
    extraction set grows to list.h + vmalloc.c) — **DIFF-PASS: 670
    dump lines identical** (evidence docs/evidence/mb20e-va-wrapper-
    20261217/; run log: gcc 16.2.1 / cargo 1.99.1 / ref d88db0afbbce).
    generate_oracle.py: **68 frozen fragments** (the rbtree-aug set +
    the list.h inlines INIT_LIST_HEAD :51-55/__list_add :165-176/
    list_add :189-193/__list_del :239-243/__list_del_entry :259-265/
    list_del_init :331-335/list_entry :647-648 + the vmalloc.c wrapper
    family find_va_links :1198-1243 … vmap_init_free_space :5407-5447
    + the MAX instantiation vmalloc.c:1086-1087 — the generator's CALL
    mode; provenance sha256 per fragment; the four occurrence
    selections recorded). The harness: the env stubs (the three WARN
    shapes — each records its own counter) + the mirrors (vmap_area
    with the FULL list field; vm_struct next/addr/size — the vmlist
    chain) + the corpus state BEFORE the generated include (the
    fragments reference kmem_cache_*/vmlist/the globals); the fragment
    dependency order load-bearing. The id spaces identical by
    construction (the C pool bump + LIFO free stack ≡ the Rust
    VmapAreaState — the dump's id columns compare directly). Corpus:
    11 scenarios (9 hand + 2 LCG) — the hand family EVERY expected
    structure HAND-DERIVED (merge-backward/forward-only/both-sides/
    overlap-warn/unlink-flow/free-space-single/gaps/dirty/merge-chain
    — the id-lifecycle walk: the free-stack pops make the merge
    targets id 1 repeatedly); the LCG family = A + I pairs only (the
    predictable bump ids — the merge/unlink dynamics are the hand
    family's — recorded); the sparse grid makes overlaps possible and
    VALID (the WARN path ×N in the randomized family — the W counters
    cumulative). The invariants (both sides, every op): the
    red-black suite + subtree_max + the LIST ≡ TREE IN-ORDER (the
    address-sort consistency — derived). The crate addition: the
    public unlink_va/unlink_va_augment wrappers (the C's :1335-1345
    inlines — the U op). **The Rust side matched byte-for-byte on the
    first full run** (the harness bring-up bugs — rebuild_linked's
    rb_first start, the fragment order, the state placement,
    ULONG_MAX — recorded in the tool README; the M-B.20e.1 algorithm
    transcriptions needed no change). Battery: vmalloc 8 + 9 + dump 1;
    rbtree 17 + dump 1; clippy 0. NEXT: **M-B.20f the payload
    integration** (mb20 after mb19b — vmap_init_free_space +
    vmap_initialized = true :5578 + the boot matrix ×8; the layering
    residual trigger: the boot-gated easy path).
    **M-B.20f (the payload integration + the boot matrix ×8) LANDED
    2026-12-17** (evidence docs/evidence/mb20f-vmalloc-free-space-
    20261217/): `mb20_vmalloc_free_space` after mb19b (the :5577 call
    follows the :5558) — the crate's vmap_init_free_space(&[]) (the
    payload's vmlist ≡ empty — the M-B.19b fact: the gap loop never
    iterates; the final-gap branch :5436-5446 fires — ONE zalloc + the
    single augmented insert of [1, ULONG_MAX)) + MB20_VMAP_INITIALIZED
    = true (:5578). The MB20_VA_STATE static: **nm-verified .data 256 B
    @0x101d288** (the new() non-zero init — LIST_HEAD :909 + ADDR_NONE
    — the MB13E precedent for small non-zero states; the M-B.12d
    concern is the 532 KB class); MB20_VMAP_INITIALIZED merged by the
    linker (zero-init write-only — recorded). **Boot matrix ×8 ALL
    DIFF-PASS** (image 33d4bde9…5051, record build-record-mb20f.json):
    reg ×4 compare_boot strict + flag ×4 check_meminfo/check_zonemap;
    8/8 RAN-TO-END; 0 panic/"Failed to allocate" markers (silent — the
    golden emits nothing); Memory identity holds (2090848+5780 =
    2096628; K-granularity footprint STABLE vs mb19b — the 256 B .data
    below granularity). The per-cpu vbq+vfree (:5542-5551) + shrinker
    (:5580-5588): DEFERRED (the per-cpu runtime / shrinker unit —
    triggers recorded). The rbtree slice COMPLETE (a→f): the core +
    the augmented layer + the oracle DIFF-PASS 2136 lines + the
    wrapper family + the oracle DIFF-PASS 670 lines + the payload
    integration ×8. Build-toolchain anomaly recorded (the release ELF
    hardlink entry post-build unopenable — the manual cargo -p stub
    clobbered it; the xtask builds canonical — the ELF verified during
    the build; the nm ran on the deps artifact). NEXT: **the per-cpu
    runtime** (design percpu-slice.md — the unlock for the qspinlock
    MCS slowpath (M-B.17b inc 2) + the vmalloc per-cpu vbq/vfree loop
    (:5542-5551) + the xarray consumer).
    **M-B.18f.1 (the per-cpu runtime allocator study) LANDED
    2026-12-17** (docs/design/percpu-slice.md §7 — open item (i)
    RESOLVED): the 3397-LOC mm/percpu.c first-chunk path decomposed;
    findings line-verified against the frozen tree. (a) The EMBED
    flow (the defconfig choice — PCPU_FC_AUTO + pcpu_need_numa
    FALSE (setup_percpu.c:127-158, :59-76)): pcpu_build_alloc_info
    (:3037 — M-B.18d landed) → areas memblock (:3042-3045) →
    pcpu_fc_alloc = **MEMBLOCK** (pcpu_fc_alloc :2956-2985 —
    memblock_alloc_from(size, align, goal __pa(MAX_DMA_ADDRESS)) —
    the non-NUMA branch) → base=min (:3072) → per unit: memcpy
    (__per_cpu_start → ptr) (:3106 — the static copy) + fc_free the
    unused tail (:3107) → base_offset = areas[group]-base
    (:3111-3114 — the M-B.18b formula producer) → pcpu_setup_first_
    chunk (:2573-2742 — unit_map/unit_off :2649-2650, the globals
    :2670-2679, the chunk alloc :2710-2741, pcpu_base_addr :2741 —
    delta producer setup_percpu.c:163). (b) Payload gaps: link.ld
    has NO .data..percpu section → static_size=0 → the SMP BUG_ON
    (percpu.c:2600) — the section + first per-cpu variables are the
    f.2 prerequisite; the memblock model can supply the FC allocs.
    (c) Decomposition: **f.2** the section infra + first per-cpu
    variables (vmap_block_queue vmalloc.c:2609-2619/:2634 +
    vfree_deferred :89-93 — the vbq loop BODY :5542-5552 stays
    blocked on llist/workqueue/xarray; the VARIABLES+section are
    NOT) → **f.3** the embed first-chunk flow (embed :3025-3133 +
    setup :2573-2742 + alloc_first_chunk :1351-1430; the host-
    testable arithmetic extends the M-B.18d/e pins; the runtime
    addresses verified at boot by a payload consumer) → **f.4+**
    consumers (qnodes slowpath + vbq body). The M-B.15 window stays
    deferred (image-specific — open item (iv)). NEXT: **M-B.18f.2**.
    **M-B.18f.2 (the .data..percpu section + the first per-cpu
    variables) LANDED 2026-12-17** (evidence
    docs/evidence/mb18f2-percpu-section-20261217/): link.ld `.data..
    percpu` section (PERCPU_SECTION — vmlinux.lds.h:1127-1131;
    placement vmlinux.lds.S:342 before .bss :363; page-aligned —
    offset_in_page(__per_cpu_start)=0 percpu.c:2601) + `__per_cpu_
    start`/`__per_cpu_end` (:1103/:1116 — the percpu.c:2822
    static_size bounds) + the first per-cpu variables (the vmalloc
    crate's VmapBlockQueue 40 B — vmalloc.c:2609-2619: lock 4 + pad 4
    + free 16 + xarray 16 (xarray.h:300-305 — the PRIMITIVE deferred,
    layout-only fields) + VfreeDeferred 40 B — :89-93: llist_head 8
    (llist.h:56-58) + work_struct 32 (workqueue_types.h:16-23 —
    deferred); the layouts HOST-TESTED (rust/vmalloc/tests/
    percpu_var_tests.rs 3/3) + the payload templates (MB18F_*
    #[link_section] zero-init — the C's empty DEFINE_PER_CPU). The
    boot-level section check (mb18f_percpu_section_check — the
    static_size precondition precursor percpu.c:2600/:2601 + the
    template containment/alignment; UNCONDITIONAL — the reg ×4
    exercise it). **Boot matrix ×8 ALL DIFF-PASS** (image
    db7a836f…8b7, record mb18f2): reg ×4 strict + flag ×4
    meminfo/zonemap; 0 panic markers; memory identity holds (2090844
    + 5784 = 2096628 — the image-specific figures +4K/-4K from the
    page-aligned section — §3.4 recorded divergence, hard checks
    unaffected). **The link.ld pattern fix**: the first build swept
    the percpu input sections into .data (`*(.data .data.*)` wildcard
    matches the second `.`) — fixed to the baseline DATA_MAIN pattern
    (vmlinux.lds.h:135 — `.data.[0-9a-zA-Z_]*` excludes
    `.data..percpu`); the broken build (f888c99b…) superseded. nm:
    `.data..percpu` PROGBITS 0x1095000 size 0x50=80 B; static_size=80.
    The vbq loop BODY (:5542-5552) stays blocked on llist/workqueue/
    xarray (f.4+ — recorded). NEXT: **M-B.18f.3** (the embed
    first-chunk flow).
    **M-B.18f.3 (the embed first-chunk flow) LANDED 2026-12-17**
    (evidence docs/evidence/mb18f3-percpu-embed-20261217/): the crate's
    embed arithmetic (embed_areas_size/base/highest_group/max_distance/
    base_offsets + the unit_tail_end identity + setup_sanity_ok +
    embed_delta — percpu.c:3025-3133/:2597-2679/:2741 +
    setup_percpu.c:163) + the payload runtime flow (mb18f3_percpu_setup
    — the sizing build_alloc_info(80, 8192, 28672, 2MiB, [4], 4) →
    upa 4 / nr_units 4 / unit_size 524288 / size_sum 40960; the memblock
    allocs (the areas 4KB + the group 2MB @ goal 16MB); the unit copies
    (the 80-byte template → each unit) + the tail frees; the sanity
    checks + the layout + pcpu_base_addr + the delta; the empirical
    access-arithmetic check). **Boot matrix ×8 ALL DIFF-PASS** (image
    93d1d1f7…15de, record mb18f3): reg ×4 strict + flag ×4
    meminfo/zonemap; 0 panic markers; the empirical check PASSED on all
    4 flag configs (the alloc < 4GB — mapped). **The bound decision**:
    the baseline's current_limit = get_max_mapped() = max_pfn <<
    PAGE_SHIFT (setup.c:1158 — the direct map's extent); the payload
    has NO direct map (the early-boot PD covers [0, 4GB)) → the bound =
    min(highest_region_end, 4GB) (the clamp inert ≤ 2GB; effective at
    -m 4096 — the high RAM excluded). **The chunk machinery DEFERRED**
    (f.3b — pcpu_alloc_first_chunk :1351-1430 + the slot/list/bitmap/md
    bookkeeping :2685-2741; the consumers are STATIC per-cpu variables
    qspinlock.c:80 / vmalloc.c:2634/:93 — no dynamic pcpu_alloc yet;
    the design §7.3 refinement). The host pins: percpu_embed_tests
    10/10 + the layout 11/11. NEXT: **M-B.18f.4** (the consumers — the
    qspinlock qnodes slowpath / the vbq loop body).
    **M-B.17b inc 2a (the qnode models + the tail arithmetic) LANDED
    2026-12-17**: the f.3 landing unblocked the MCS slowpath (the
    per-cpu runtime exists). The spinlock crate: McsSpinlock (16 B —
    mcs_spinlock.h:4-8: next/locked/count) + QNode (16 B —
    qspinlock.h:40-45, PARAVIRT_SPINLOCKS unset) + _Q_MAX_NODES 4
    (qspinlock.h:16) + encode_tail/decode_tail/grab_mcs_node
    (qspinlock.h:52-75 — the tail encoding over the existing _Q_TAIL_*
    constants). Host tests 5/5 (qnode_tests.rs) + the existing 6/6;
    clippy 0; the boot sanity DIFF-PASS (image 7719bcb5…0de — the
    crate-only unit, no payload behavior change). The decomposition
    (concurrency-slice.md §7): **2b** the atomic helpers + the pending
    fastpath (qspinlock.c:172-228); **2c** the queue path
    (qspinlock.c:234-401) + the qnodes per-cpu variable (the payload
    section — qspinlock.c:80 DEFINE_PER_CPU_ALIGNED); **2d** the
    oracle (the invariants, not traces — open item (i)). NEXT:
    **M-B.17b inc 2b**.
    **M-B.17b inc 2b (the atomic helpers) LANDED 2026-12-17**: the
    spinlock crate's slowpath foundation — queued_fetch_set_pending_
    acquire (qspinlock.h:183-187/the arch :16-31 — the fetch_or's
    return = the result), clear_pending (:86-89), clear_pending_set_
    locked (:99-102), xchg_tail (:158-173 — the cmpxchg loop),
    set_locked (:196-199) + _Q_LOCKED_PENDING_MASK (:77). Host tests
    5/5 (helper_tests.rs) + the existing 11/11; clippy 0; the boot
    sanity DIFF-PASS (image 07a4e32a…611 — the crate-only unit, no
    payload behavior change; the slowpath stub stays until 2c). NEXT:
    **M-B.17b inc 2c** (the queue path + the qnodes variable + the
    per-cpu access + the contention tests).
    **M-B.17b inc 2c (the MCS slowpath + the qnodes) LANDED
    2026-12-17** (evidence docs/evidence/mb17b2c-qspinlock-slowpath-
    20261217/): the slowpath mirror (qspinlock.c:152-402 — the pending
    fastpath :172-228 + the queue path :234-401; the pv/lockevent/
    tracepoint compile-out) + the SlowpathContext (the C's globals as
    parameters) + the McsSpinlock fields → atomics (the shared
    next/locked — the Relaxed + the fences; the layout preserved 16 B)
    + the qnodes per-cpu variable (the payload section — qspinlock.c:80
    DEFINE_PER_CPU_ALIGNED — 64 B, 64-aligned via the Mb18fQNodes
    wrapper; the lld placed it first → static_size 80 → **144**, the
    f.2 check updated) + the contention host tests (slowpath_tests.rs
    2/2 — the 4-thread MCS queuing with the start barrier: the mutual
    exclusion + the completion + the balanced counts) + the existing
    16/16; clippy 0. **Boot matrix ×8 ALL DIFF-PASS** (image
    34461222…5d): reg ×4 strict + flag ×4 meminfo/zonemap; 0 markers;
    the memory identity holds (the figures identical to mb18f3 — the
    64 B below granularity). The per-cpu wiring (the state → the
    context builder): deferred to the consumer (the SMP slice —
    recorded). NEXT: **M-B.17b inc 2d** (the oracle — the C
    differential).
    **M-B.17b inc 2d (the qspinlock oracle differential) LANDED
    2026-12-17** (tools/oracle/spinlock/ — generate_oracle.py 27 frozen
    fragments: the qspinlock_types layout + the _Q_* constants + the
    ACTIVE _Q_PENDING_BITS == 8 helpers (the occurrence-0 anchors + the
    must_contain pins asserting the ACTIVE shapes — the #else twins at
    qspinlock.h:132-173 excluded) + the MCS arch hooks (generic —
    x86 defines no override, grep-verified) + the fast path + the
    qnodes per-cpu + the pv no-ops (PARAVIRT_SPINLOCKS unset → these
    ARE the pv hooks) + queued_spin_lock_slowpath qspinlock.c:152-402;
    the config-pin set asserted vs the reference .config: PARAVIRT_
    SPINLOCKS/LOCK_EVENT_COUNTS/QUEUED_SPINLOCKS_TRACE_CONTENDED_
    RELEASE/LOCK_STAT/DEBUG_SPINLOCK unset + NR_CPUS=64; the
    virt_spin_lock ≡ false reduction — the static key has NO enable
    path with PARAVIRT_SPINLOCKS unset (grep-verified) + the generic
    fetch_set_pending (the x86 btsl asm is host-incompatible —
    identical fetch_or semantics, the 2b record)). THE DETERMINISM
    MODEL (the concurrent byte-diff): the driver (the harness main —
    never takes the lock) stages virtual-cpu workers via LOCK-WORD
    RENDEZVOUS (W records — between rendezvous the system is quiescent
    since every parked thread sits in a non-mutating wait loop) → the
    staged scenarios dump byte-exact state; the stress scenarios dump
    INVARIANTS only (the CS total, the max-concurrency gauge, the
    quiesced val + counts); run.sh runs BOTH sides ×8 and asserts the
    cross-repeat identity. Corpus: 10 scenarios (f1 fast-path; p2 the
    pending handover; p2n the :198 contention-no-undo branch; pn the
    :172 pending-loop BUDGET EXHAUSTION; nn the :252 no-node fallback
    (synthetic count 4 → idx 4); n3 the max node idx 3 (tail 0xb0000);
    pud the :200 UNDO branch + decode_tail + the waitqueue link +
    set_locked + the MCS handoff; q3 the FIFO queue handoff; s2/s4 the
    2-/4-way stress). **THE ORACLE CAUGHT A REAL MIRROR BUG**:
    clear_pending_set_locked was the 2b fetch_and + fetch_or (two RMWs)
    — the baseline is ONE atomic halfword store (WRITE_ONCE(lock->
    locked_pending, _Q_LOCKED_VAL), qspinlock.h:99-102); the two-RMW
    word window (bits 0-15 == 0) admitted a fast-path cmpxchg steal →
    TWO SIMULTANEOUS HOLDERS (the s2 gauge maxcs == 2 in ~50% of
    pre-fix runs; the C oracle NEVER shows it). FIXED: the single-word
    CAS loop (indivisible; the tail bits preserved — every word
    mutation in the mirror is word-granular CAS/RMW → the word view
    stays consistent; the halfword-composition argument recorded in
    the doc-comment). The staging surface added: QSpinlock::{set_val,
    or_val, andnot_val} (#[doc(hidden)] — the oracle-driver model of
    the C harness's driver writes; NOT kernel API — the rbtree
    peek-surface precedent). **DIFF-PASS: 135 dump lines byte-identical
    ×8 repeats per side**; the E-order records prove the FIFO handoff
    (pud 0,2,1 / q3 0,1,2) + the node post-states (locked 1/0, the
    next-links (1,0)/(2,0)) + the counts (4/3 the pre-set survivors)
    all agree. spinlock 19/19 host tests, clippy 0, the no_std check
    clean; **boot sanity (crate-only — the slowpath is DCE'd from the
    payload: the image/payload sizes byte-IDENTICAL to mb17b2c
    614568/56816)**: reg-2048 strict DIFF-PASS + flag-2048
    meminfo/zonemap DIFF-PASS (the Memory: figures unchanged
    2090676+5952=2096628) + 0 panic markers (evidence docs/evidence/
    mb17b2d-qspinlock-oracle-20261217/, image 17800949…d8db, record
    build-record-mb17b2d.json). **M-B.17b (the qspinlock) COMPLETE:
    inc 1 (layout + fastpath) + inc 2 (the MCS slowpath + qnodes) +
    inc 2d (the oracle differential)**. NEXT: the RCU callback
    infrastructure (call_rcu + the callback list — unblocks the xarray
    x.4 mutation) OR the workqueue primitive (unblocks the vmalloc vbq
    loop).
    **The llist primitive LANDED 2026-12-17** (rust/llist — include/
    linux/llist.h 317 LOC + lib/llist.c): the LlistHead/LlistNode
    (8 B each — llist.h:56-62) + the operations (init_llist_head/
    init_llist_node/llist_on_list/llist_empty/llist_next/llist_add_
    batch/llist_add/llist_del_all/llist_del_first/llist_del_first_init/
    llist_del_first_this/llist_reverse_order) + 9 host tests
    (llist_tests.rs — the single-threaded + the concurrent add/del —
    the lockless cmpxchg loops) + clippy 0. The raw-pointer model (the
    C's pointer API). The payload integration (the vfree_deferred list
    vmalloc.c:5550): deferred (the vbq loop — blocked on workqueue/
    xarray). The workspace member added.
    **The xarray FOUNDATION (x.1) LANDED 2026-12-17** (rust/xarray):
    the constants (XA_CHUNK_SHIFT 6/SIZE 64/MASK 63; XA_MAX_MARKS 3/
    XA_MARK_LONGS 1; XA_ZERO_ENTRY 1030/RETRY 1026; XARRAY_MULTI=y —
    reference defconfig .config:5108) + the entry encoding (xa_mk_value/
    xa_to_value/xa_is_value; xa_mk_internal/xa_to_internal/xa_is_internal;
    xa_mk_node/xa_to_node/xa_is_node; xa_mk_sibling/xa_to_sibling/
    xa_is_sibling; xa_tag_pointer/xa_untag_pointer/xa_pointer_tag;
    xa_is_err/xa_err) + the struct models (XArray 16 B; XaNode 576 B —
    offsets pinned) + xa_init/xa_init_flags/xa_empty + the RCU pointer
    helpers (rcu_assign_pointer/rcu_dereference/rcu_dereference_protected)
    + 11 host tests (xarray_tests.rs) + clippy 0. The tagged-pointer
    model (entries as u64). The tree operations are the later sub-units
    (x.2 traversal / x.3 mutation / x.4 API).
    **The xarray xas TRAVERSAL (x.2) LANDED 2026-12-17** (rust/xarray):
    the XaState model (xarray.h:1354-1365 — 56 B, offsets pinned) +
    XA_STATE/XA_STATE_ORDER + the read-path traversal (xas_start
    xarray.c:182-203 / xas_descend :204-220 / xas_load :237-251 +
    xas_reload xarray.h:1614-1632) + the helpers (xas_valid/invalid/
    error/set_err/reset/retry xarray.h:1435-1540 + get_offset
    xarray.c:145-148 + xa_entry/xa_is_retry/xa_zero_to_null) + XAS_BOUNDS/
    XAS_RESTART + 7 host tests (xarray_tests.rs — the single-entry/
    empty/two-level/sibling trees + the helpers) + clippy 0. The node
    derefs are the unsafe (the caller's invariant).
    **The xarray READ-PATH API (x.3) LANDED 2026-12-17** (rust/xarray):
    xa_load xarray.c:1617-1630 (the read-path wrapper) + xas_find
    :1396-1444 (the find scan) + xas_move_index/xas_next_offset :156-
    167 + xa_parent xarray.h:1240-1245 + xas_not_node :1488-1491 + the
    rcu_read_lock/unlock no-ops (rcupdate.h:110-120/__rcu_read_lock —
    the early-boot no-scheduler reduction, recorded) + 5 host tests
    (xarray_tests.rs — the load wrapper/find first/empty/bounds/
    helpers) + clippy 0. The mutation (xas_store/xas_create/node
    cache) is DEFERRED to x.4 (blocked on the RCU call_rcu node-free +
    the slub node cache). NEXT (after the qspinlock 2d oracle — DONE,
    see above): **the RCU callback infrastructure** (call_rcu + the
    callback list — unblocks x.4).
    **M-B.21a (the RCU callback-slice design) + M-B.21b (the
    segcblist mirror) LANDED 2026-12-17** (docs/design/
    rcu-callback-slice.md — the config pin set: TREE_RCU=y/PREEMPT_RCU/
    RCU_TRACE=y, RCU_LAZY unset (→ call_rcu ≡ non-lazy, enable_rcu_lazy
    = false), RCU_NOCB_CPU unset (→ segcblist.len plain long,
    is_offloaded ≡ false), RCU_EXPERT unset, NR_CPUS=64; the scope
    reduction JUSTIFIED from baseline source: the payload is at the
    RCU_SCHEDULER_INACTIVE analogue where the BASELINE itself only
    enqueues (the __call_rcu_common early-boot branch; rcu_blocking_is_
    gp tree.c:3310+ = the baseline's own vacuous-GP model; nothing
    invokes callbacks pre-scheduler) + the explicit deferred-scope list
    (the whole rcu_state/rcu_node GP machinery, rcu_gp_kthread,
    softirq rcu_core/rcu_do_batch, synchronize_rcu non-vacuous,
    expedited, barrier, nocb, lazy, tasks, SRCU, stall — gated on the
    scheduler/timers slice, same baseline dependency); the advance
    GP-seam = GpPollState injection (the identical
    poll_state_synchronize_rcu_full tree.c:3620-3629/3667-3675 +
    rcu_seq_done_exact rcu.h:182-188 arithmetic — INCLUDING the 2-GP
    guard-band quirk: lags ≥ 2*RCU_SEQ_GP read COMPLETED — one host
    test expectation corrected to the baseline semantics, not the
    reverse). rust/rcu: RcuHead (callback_head types.h:254-257) +
    RcuGpSeq (rcupdate.h:61-64) + RcuCblist + SegCbList (the plain-len
    variant) + the FULL rcu_segcblist.c API (init/disable/enqueue/
    entrain/extract_done/extract_pend/insert_count/insert_done/
    insert_pend/advance_compact/advance/accelerate/merge + the
    rcu_segcblist.h inlines empty/n_cbs/flags/restempty/segempty/
    is_enabled/is_offloaded + the segcblist.h accessors +
    rcu_cblist_{init,enqueue,flush_enqueue,dequeue} — every function
    grep-verified SELF-CONTAINED (no rcu_state/rcu_data) → byte-exact
    oracle diffable at 21c) + 12 host tests (layout pins 152 B/
    offsets hand-derived; init/enqueue-FIFO/entrain-oldest-segment/
    accelerate-label-and-merge/advance-move-and-compact/extract+
    insert done and pend roundtrips/merge-sweep-and-reinit/poll_full/
    rcu_seq wrap arithmetic incl. the guard band; the seeded-LCG fuzz
    600 steps × 5 pinned seeds over the legal op combos — the
    CPU-hotplug merge sweep flow — all structural invariants: len ==
    Σseglen, chain-walk == n_cbs, tail-boundary monotonicity ==
    segment lengths, the WAIT⇒NEXT_READY invariant
    rcu_segcblist.h:51-52) + clippy 0 + x86_64-unknown-none clean;
    CRATE-ONLY (not payload-linked — no boot sanity per the
    rbtree/llist precedent). **M-B.21c (the call_rcu enqueue mirror +
    the C-oracle differential) LANDED 2026-12-17**: rust/rcu adds
    RcuData (the rcu_data fields the enqueue path touches: cblist/
    mynode-grpmask/qlen_last_fqs_check/n_force_qs_snap/blimit) +
    DEFAULT_RCU_QHIMARK (tree.c:421) + the __call_rcu_common/
    call_rcu_core/call_rcu reference-config mirror (the irqs-off
    direct-enqueue gate tree.c:3072, the early-boot
    !enabled⇒init-then-enqueue branch :3188-3197, the
    WARN_ON_ONCE(!func) return-without-enqueue :3163, debug/
    check_cb_ovld no-op legs under the pins, the qhimark GP-kick
    GUARD evaluated identically with the BODY as the recorded seam —
    design §3); 7 call_rcu host tests (FIFO+func storage, NULL-func,
    entrain-then-call ordering, irqs-off gate, kick boundary
    strict-greater [test-expectation fix], 12-enqueue qhimark
    pass-through) + tools/oracle/rcu (27 frozen fragments —
    rcu_segcblist.{c,h}+kernel/rcu/rcu_segcblist.h wholefile + the
    tree.c enqueue set + rcu_seq math + callback_head; the spinlock
    template; the fuzz scenarios expanded CONCRETELY from pinned
    seeds so C+Rust replay the identical corpus text; the environment
    model discards the lockdep-macro args) + the mirror interpreter
    rust/rcu/tests/oracle_dump.rs (O/K grammar: n_cbs/seglens/
    tail-bounds/gp_seq/retval/guard-counter/WARN-counter + the full
    chain order per op; per-site-global-ONCE warn model — an
    oracle-caught interpreter correction: disable fires TWO warn
    sites). **DIFF-PASS: 5830 dump lines byte-identical, x8 repeats
    both sides, 23 scenarios/2887 ops** (evidence docs/evidence/
    mb21c-rcu-oracle-20261217/ — dumps gzipped, corpus+provenance+
    build-record); workspace 445 green, clippy 0, no_std clean;
    PAYLOAD-UNTOUCHED verified (rcu ∉ payload dep graph via cargo
    tree; clean-HEAD worktree build: setup sha byte-identical +
    sizes 614568/56816 byte-identical; cross-build payload-sha drift
    = the known embedded BUILD_TIMESTAMP banner — recorded).
    **M-B.21d (xarray x.4 mutation + the xarray oracle differential)
    LANDED 2026-12-18**: rust/xarray x.4 (the prior session —
    xas_store/xas_expand/xas_create{,_range}/xas_nomem/xas_destroy/
    xas_shrink/xas_delete_node/xas_free_nodes/update_node/the mark
    ops + the xa_load/__xa_erase/__xa_store wrappers + the
    radix_tree_node_cachep LIFO pool model + xa_node_free→call_rcu +
    the scripted xa_gp_step) + tools/oracle/xarray (41 frozen
    fragments: the 21c RCU seam set + rcu_seq_snap + the gfp bit
    enum/define blocks + xarray.h wholefile + lib/xarray.c:33-961
    mutation core + :1617-1746 wrappers + radix_tree_node_rcu_free;
    the 21c environment model + the node slab-pool/fail-knob mirror
    + the same scripted gp_step; 19 scenarios/2158 ops incl. 5
    xorshift64 fuzz streams) + the mirror interpreter
    rust/xarray/tests/oracle_dump.rs. **DIFF-PASS: 21135 dump lines
    byte-identical, x8 repeats both sides** (evidence docs/evidence/
    mb21d-xarray-oracle-20261218/ — dumps gzipped sha
    0300a8bc…139a both, corpus+provenance+build-record). THREE
    oracle-caught corrections: (1) __GFP_BITS_SHIFT = ___GFP_LAST_BIT
    = **24** at this defconfig (LOCKDEP=n drops ___GFP_NOLOCKDEP_BIT,
    KASAN_HW_TAGS=n drops 2 — the mirror's 27 was a LOCKDEP=y-era
    reading; the aggregate-mark bit 1<<24 vs 1<<27 diverged the
    xas_shrink aggregate-CLEAR leg; host pins 1<<27/1<<29 →
    1<<24/1<<26); (2) IS_ENABLED must pin per-config (the kernel
    kconfig.h config_enabled scheme + -DCONFIG_XARRAY_MULTI=1 — the
    21c blanket 0 disabled the sibling-collapse in xas_load/
    xa_is_sibling; HOTPLUG_CPU/PREEMPT_COUNT=1 pinned inert through
    the offloaded-flag short-circuit); (3) the dump grammar's
    binary-relative pointers (multi-store ret entries + the plain
    parent field tokenized via the pool range). Faithful semantics
    re-confirmed against the frozen source: the xas_clear_mark walk
    stops at node_any_mark (phantom mark_all bits keep it in-leaf —
    the aggregate stays SET through stores); xa_is_node = internal &&
    >4096 with plain-pointer parents; xas_load/xas_descend raw-entry
    returns; xas_max's order-7 root-pair arithmetic. Host battery 37
    (mutation 13 incl. the corrected pins), workspace 459 green,
    clippy 0 (xarray --all-targets + rcu), no_std clean; PAYLOAD-
    UNTOUCHED (xarray ∉ payload dep graph — crate-only, rbtree/llist/
    rcu precedent, no boot gate).
    **M-B.22a (the vmap_area-allocator design) + M-B.22b (the
    substrate + pool family) LANDED 2026-12-18**: design note
    `docs/design/vmap-area-allocator.md` (the mm/vmalloc.c v7.3.9 pool
    allocator landscape :904-2560; the reference-config pins — KASAN/
    DEBUG_VM unset, `DEBUG_AUGMENT_LOWEST_MATCH_CHECK` literal 0 :891,
    the gfp enum ending at ZEROTAGS=23 with `___GFP_NOLOCKDEP`=0 :96,
    `GFP_RECLAIM_MASK` mm/internal.h:146 = bits {5,6,7,10,11,13,14,15,
    16,17,19}; the model = ONE vmap_area arena shared across
    containers (a C vmap_area is in exactly one at a time — the design
    §4.2 single-subtree-home argument) + the (tree, head)-parameterized
    wrapper family + the `VaHeads` bit-31 head-ref table + the scripted
    seams §5 (cpu parameter, no-op qspinlocks, WARN/BUG counters, the
    workqueue/TLB/notifier steps landing in 22d); the decomposition
    22b/22c/22d/22e + the oracle plan). M-B.22b implementation:
    `rust/vmalloc/src/va_heap.rs` (the list.h op set — add/add_tail/
    del_entry/del_init/move_tail/replace/replace_init/empty/first/last,
    the C write orders preserved; the `HeadTable` trait + `HeadSlot`
    (single, ≡ the legacy `LIST_HEAD` sentinel) + `VaHeads<NN>` (the
    global/busy/lazy/purge/256×pool/transient index scheme); the
    `VaCache` (bump + LIFO + the 21d-style fail knob making the ENOMEM
    legs reachable + the counters); the generic `find_va_links`/
    `get_va_next_sibling`/`__link_va`/`__unlink_va`/`__merge_or_add`/
    `augment_tree_propagate_from`/`insert_vmap_area{,_augment}` over a
    `Heap` parts-bag) + the **VmapAreaState DELEGATION REFACTOR**
    (gate: the frozen va-wrapper oracle **re-run DIFF-PASS 670 lines
    byte-identical** — the refactor is behavior-preserving) + `VmapArea`
    widened with `flags` (vmalloc.h:74 — the vn_id composite) + `vm`
    (:71) (payload-touched: MB20_VA_STATE 256→352 B .data, nm-verified;
    payload file size UNCHANGED 614568 — padding absorbed) +
    `rust/vmalloc/src/vmap_alloc.rs` (`VmapAlloc<CAP,NN,NC>`: the vn_id
    codecs :1029-1067 incl. the encode-WARN + the decode UINT_MAX-wrap
    NO-warn leg, `va_size` :1071, the node geometry :993-1006,
    `size_to_pool_idx` :1932 incl. the size-0 underflow,
    `node_pool_add_va` :1943 (head-insert + len), `node_pool_del_va`
    :1961 (aligned+sane pop, the list_move_tail rotation, the 3 err
    WARN legs entry-STAYS), `node_alloc` :2004 (the vmalloc-bounds/
    single-node fallback → vn 0 UN-encoded vs the pool-miss ENCODED
    return, `cpu % nr` via the seam)). 16 NEW host tests
    (`tests/va_pool_tests.rs`: codec round-trips + wrap/invalid, pool
    boundaries + underflow, LIFO order, hand-pinned 3-cycle rotation,
    the 3 sanity legs, node_alloc routing/encoding, the head-table
    index disjointness, the list-op walks, the fail knob + LIFO reuse,
    a 400-op fuzz len≡walk) — **vmalloc 37, workspace 475 green**;
    clippy 0 (`-p vmalloc --all-targets --no-deps`), no_std clean;
    **PAYLOAD boot matrix ×8 ALL DIFF-PASS** (image
    96ed1369…01c; reg ×4 strict 7/7 + flag ×4 meminfo[1-4]+zonemap;
    8/8 RAN-TO-END, 0 panic markers; evidence `docs/evidence/
    mb22b-va-allocator-substrate-20261218/`). **M-B.22c (the
    allocation path) LANDED 2026-12-18 (fd7bbd9)**: the augmented
    search (`find_vmap_lowest_match` + the rollback walk with the
    `vstart = va_start+1` shift :1639), the fit/split family
    (`va_clip` NE-preload + GFP_NOWAIT fallback, `va_alloc` −ERANGE),
    `__alloc_vmap_area` + the adjust rule :1873 — observable ONLY via
    descent pruning (the self-match never consults length; pinned
    with a crafted left-subtree geometry) — `alloc_vmap_area`
    (validation/EBUSY/node fast path/retry/overflow seam/notifier/
    BUG_ON trio; a node pool-miss STILL returns the encoded vn_id
    :2022) + `free_vmap_area` = busy unlink +
    `merge_or_add_vmap_area_augment`. TWO model-bugs caught by the
    fuzz: the merge wrapper's trailing `augment_tree_propagate_from`
    restore :1549-1558 (merges mutate an IN-TREE sibling) and the
    alloc field-store SCALAR-MIRROR sync (C augment reads live
    va_size; the scalar slot must track the :2124 stores — LIFO slot
    reuse exposed it). Seam: `reclaim_seam_count` + `seam_inject`
    gated by `seam_inject_at` + the `notifier_freed` one-shot + the
    cond_resched/pr_warn counters. 17 new tests (`va_alloc_tests.rs`
    — the 600-op FUZZ runs the exact lowest-match brute-force
    cross-check + full-state invariants in EVERY state). vmalloc 54,
    workspace 492, clippy 0, no_std clean; crate-only, no boot gate.
    **M-B.22d (the lazy/purge/decay choreography) LANDED 2026-12-18
    (88809dc)**: `free_vmap_area_noflush` (WARN leg + the TRUNCATED
    `decode_vn_id(va->flags)` + the encoded-vn-vs-addr routing + the
    coalescing drain-schedule seam), `lazy_max_pages`
    (`fls(num_online_cpus())*8192`, scripted `online_mask`),
    `reclaim_list_global` — the C's `list_add`-splice semantics leave
    the DECAY/LOCAL transient heads DANGLING (faithful; re-INIT at
    entry, so they are not observables — caught while the fuzz's
    "transients empty" invariant failed), `decay_va_pool_node` (~25%
    left-objects partial decay + full + re-attach + the TMP
    `VaHeads` slot), `purge_vmap_node` (pool-recycle gate: valid vn +
    `!skip_populate` + `size ≤ 256` pages), `__purge_vmap_area_lazy`
    (the lazy-swap via the NEW `RbTree::set_root` = the
    `WRITE_ONCE(root.rb_node, NULL)` :2392, the [start,end) clamp,
    the helper-budget inline/deferred TWO-PASS execution ORDER as the
    workqueue seam), the descending-wrap `find_vmap_area`/
    `find_unlink_vmap_area` node cycles, the `va_drain_step` scripted
    entry; the 22c overflow seam now calls the REAL body. The payload
    LINKS rbtree/VaHeads → payload shifted (`init_size` +1) → FULL
    boot matrix ×8 ALL DIFF-PASS (image 2eab5f6e; reg strict ×4 +
    flag meminfo/zonemap ×4, 8/8 ran-to-end, 0 panic markers).
    15 new tests (`va_lazy_tests.rs` incl. the 400-op fuzz with the
    `vmap_lazy_nr ≡ lazy+purge pages` bracket invariant). vmalloc 69,
    workspace 507, clippy 0, no_std clean.
    **M-B.22e (the va-alloc C-oracle differential) LANDED 2026-12-18
    (55f715d)**: `tools/oracle/va-alloc/` runs the WHOLE slice
    (vmalloc.c:947-2568: the wrap/augment family, search/fit/clip/
    alloc/free, node/pool/preload, the 22d lazy/purge/decay
    choreography) as REAL frozen C behind `#line` anchors (WARN table
    keyed on original lines; unregistered WARN = abort) against a
    scripted-seam harness (workqueue coalescing, cpumask, notifier,
    the exact-LIFO/knob fake `kmem_cache`, KASAN=n shapes); a shared
    3000+-op corpus (11 hand scenarios + 60 seeded fuzz, lifecycle
    container GUARDS making mis-ordered ops two-sided `= skip`) drives
    the C oracle AND a Rust `VmapAlloc<64,4,4>` interpreter emitting
    the identical per-op state dump (arena/FT/BT/L*/PL/LP/V/CS/CA/NE/
    GN/ON/WM/SC/NP/SK). DIFF-PASS: 89,503 lines byte-identical, x8
    determinism both sides. Model finding (fixed the faithful
    direction): the slice's cache sites are `kmem_cache_alloc[_node]`
    - NO zeroing (:1794/:1924/:2081; only :5437 zallocs) ->
    `Heap::alloc_raw` split from `alloc_va`; the stale-field V lines
    now match (WARN_ONCE dump counters key on first-fire-per-reset).
    Recorded: `purge_fragmented_blocks_allcpus` excluded (pcpu-blocks
    subsystem, harness-inert), WARN slot 4 merges :1840+:1987, slot 6
    (:1018) unreachable. vmalloc + workspace + clippy-0 + kernel
    no_std check all green. Evidence `docs/evidence/
    mb22e-va-alloc-oracle-20261218/`.
    **M-B.18f.4a (xarray x.5: cmpxchg/insert) LANDED 2026-12-18
    (0b197ac)**: `__xa_cmpxchg_raw`/`__xa_cmpxchg`/`xa_cmpxchg` +
    `__xa_insert`/`xa_insert` mirrored; the xarray oracle extended
    (ops I/M, 42 fragments): 21410 lines byte-identical x8 both
    sides; the reserved-ZERO_ENTRY false-success quirk + the
    cmpxchg-to-NULL erase asymmetry + the nomem-refill + the
    TRACK_FREE mark leg pinned; 4 hand-derived host tests; xarray
    41 tests, clippy-0, no_std clean.
    **M-B.18f.4b/c (the vbq loop body) LANDED 2026-12-18
    (11ba724)**: new primitive crates rust/list (ListHead/
    INIT_LIST_HEAD) + rust/workqueue (Work/INIT_WORK — WORK_DATA_INIT
    = 0xFFFFFE00000); spinlock spin_lock_init; xarray xa_init spin
    leg; the vmalloc layout types embed the real primitives; payload
    mb18f4_vbq_init (five stores/cpu over the embed chunk + the boot
    verification pass; the delayed_vfree_work panic-model POINTER —
    handler boundary = the vfree unit). Boot matrix x8 DIFF-PASS
    (image d7358ccf — reg x4 strict + flag x4 meminfo/zonemap), 7
    new host tests, workspace 68 suites, clippy-0, no_std clean.
    Evidence docs/evidence/mb18f4-vbq-loop-20261218/. NEXT: the
    Evidence docs/evidence/mb18f4-vbq-loop-20261218/. M-B.17c
    RESOLVED via 18f.4b/c (spin_lock_init exposed + the vbq->lock
    per-cpu consumer boot-verified; the qnodes SLOWPATH wiring stays
    deferred — zero contention pre-smp_init, the golden slowpath runs
    0 times — trigger = the SMP/scheduler slice; recorded in
    concurrency-slice.md).
    **M-B.23a (the vmap-node shrinker) LANDED 2026-12-18
    (97018b2)**: new crate rust/shrinker (struct shrinker 120 B — the
    !MEMCG/!SHRINKER_DEBUG field set, all offsets pinned;
    shrinker_alloc shrinker.c:690-747 + shrinker_register :751-772;
    VALUE model per 19b item (i), forbid(unsafe_code)); payload
    mb23a_vmap_node_shrinker (vmalloc.c:5580-5588 after mb20f, flag-
    gated, silent + boot verification pass) — vmalloc_init now FULLY
    MIRRORED (16c→18f.4b/c→19b.3→20f→23a; vmlist loop ≡ empty). THE
    FIRST small-kmalloc boot consumers (kmalloc-128 + kmalloc-8 via
    the kmalloc_slab decode). Boot matrix x8 DIFF-PASS (image
    aa3d9d66 — reg x4 strict + flag x4 meminfo/zonemap); 4 host tests,
    workspace 70 suites, clippy-0, no_std clean. Boundaries: reclaim
    callback CALLS (panic models, 0 fires — VM reclaim slice), multi-
    shrinker ForeignPrev (FS/dcache slice), kfree model (first kfree
    consumer). Evidence docs/evidence/
    mb23a-vmap-node-shrinker-20261218/. NEXT: the start_kernel MID-
    WINDOW emission slice (golden defconfig L104-115 — Dynamic
    Preempt: lazy + the rcu_init block + NR_IRQS + srcu_init +
    clocksource jiffies; directly golden-observable, all primitives
    exist; design note + site derivations in flight). Later golden-
    order windows: L95-96 (Kernel command line / printk log buffer),
    L116-117 (Console / printk ttyS0), L131-137 (pid_max/SELinux/VFS),
    L141-142 (SRCU pair), L144-151 (smp bringup); the vfree/
    delayed_vfree_work body unit stays queued (no boot-observable
    vmalloc/vfree consumers yet).
    **PUBLICATION 2026-12-18**: the repository is now PUBLIC at
    github.com/JeremySu0818/Ferrinux (authorized). Pre-push audit
    (worktree + ALL 181 revisions): zero secret/token/key patterns; no
    binaries tracked; PII limited to the maintainer's own git identity +
    build-machine identifiers inside byte-exact golden fixtures
    (retained — redaction breaks the differential evidence chain).
    Added: LICENSE (GPL-2.0-only, text verbatim from the pinned
    upstream LICENSES/preferred/GPL-2.0), SPDX headers on all 120
    rust/tools sources (gates re-verified post-change), README.md
    (mission/honest status/verification/build/limitations), and
    docs/publish-audit-20261218.md (the full audit record). origin/main
    tracking established; commits push as they land.
    **M-B.24 (the start_kernel mid-window) LANDED 2026-12-18
    (eac3c35)**: golden L104-115 window (Dynamic Preempt: lazy + the
    rcu_init announce block + NR_IRQS triple + srcu_init arm + jiffies
    clocksource triple) emitted by mb24_start_kernel_window (flag-
    gated, golden order after mb13e) with every value DERIVED (design
    boot-mid-window-slice.md §2 — enlistment j=100 formula, tasks
    shift/lim ilog2, arch_probe_nr_irqs clamp chain with the pinned
    q35 gsi_top=24, the clocksource.c registration arithmetic); new
    crate rust/clocksource (5 host tests pinning the golden triple);
    new checker tools/tests/check_rcu_window.py. Boot matrix x8
    (image 8c6dbadd) 20/20 DIFF-PASS (reg x4 strict + flag x4
    meminfo/zonemap + window x4 byte-exact incl. TABs); verification
    pass 0 fires; workspace 73 suites, clippy baseline. First-run
    per-record prefix defect caught pre-gate and fixed. Boundaries
    B-24-1..5 recorded. NEXT: the announce pair window (golden
    L116-117 "Console: colour VGA+ 80x25" + "printk: console [ttyS0]
    enabled" from zeropage screen_info + the console= parse; L141-142
    the srcu_bootup_announce pair "Hierarchical SRCU implementation."
    + "Max phase no-delay instances is 400." — pure config constants),
    inserted before the Memory: emit; then L131-137 (pid_max/SELinux/
    VFS/dquot/hash-table derivations) and L94-96 (percpu Embedded =
    image-specific policy + Kernel command line echo + printk log
    buffer arithmetic).
    **M-B.25 (the announce pair window) LANDED 2026-12-18**: golden
    L116-117 ("Console: colour VGA+ 80x25" + "printk: console [ttyS0]
    enabled") + L141-142 (the srcu_bootup_announce pair, phase=400
    derived from 2*USEC_PER_SEC/HZ/5 clamped) emitted by
    mb25_console_srcu_announce (flag-gated, after mb24, before
    Memory:). THE SCREEN_INFO PROVENANCE BLOCKER RESOLVED: the
    golden's si values are NOT loader-filled — the baseline fills
    them in its own real-mode set_video() (main.c:174-175 →
    store_mode_params x2 INT10 AH=03/0F + BIOS-data 0x44a/0x484/0x485
    + probe_cards(0)→vga_probe INT10 AX=1200/1A00 → ega_bx+isVGA →
    set_mode(NORMAL_VGA)→vga_set_basic_mode + force_x/y=80/25 →
    vid_mode 0x0f00-then-0xffff + store #2). setup.S now mirrors
    that path in the E-001 asm domain (store_mode_params/vga_probe/
    set_basic_mode; first attempt c467e570 failed loud on all-zero
    si exactly as designed — that failure drove the analysis); the
    payload vgacon chain (vgacon.c:188-322 branch model) reads the
    RUNTIME si. check_rcu_window.py extended to the anchor-assembled
    16-line modeled sequence (mid-12 + console pair + SRCU pair).
    Boot matrix x8 (image 2ecfe4a2, setup b40268cb) 16/16 DIFF-PASS
    (reg x4 strict + flag x4 meminfo/zonemap + window x4 byte-exact);
    workspace 73 suites, clippy baseline 8, no_std check clean.
    Design §6 (full citations + boundaries B-25-1..3 + closed
    set_video deviation + open vesa/edid/save_screen legs). Evidence
    docs/evidence/mb25-announce-pair-20261218/. NEXT: L131-137
    (pid_max: default/minimum kernel/pid.c:829 + SELinux Initializing
    hooks.c:7968 + dquot 6.6.0/nr_hash dquot.c:2951/2977 + Mount-
    cache/Mountpoint-cache namespace.c:6512-6519 via the existing
    alloc_large_system_hash model + nullfs :6471); then L95-96
    (Kernel command line echo init/main.c + printk log-buffer
    arithmetic printk.c:1145 — pin prb_desc/printk_info sizes) and
    L94 (percpu Embedded — image-specific policy decision).
    **M-B.26 (the pid/security/vfs window) LANDED 2026-12-18**: golden
    L131-137 (pid_max default/minimum — derived min/max chain with the
    PIDS_PER_CPU 1024/8 this baseline + RESERVED_PIDS+1=301 + SMP=4 pin;
    SELinux "Initializing." via security_init LSM .init; dquot_6.6.0 +
    nr_hash 4096/8=512; Mount-/Mountpoint-cache via the mb14
    alloc_large_system_hash model at scale 19 low 0 with the EARLY
    nr_kernel_pages/nr_all_pages statics THREADED from mb14 (memory-
    scaled 512/1024/4096/8192 all derived); nullfs announce) emitted
    between the M-B.25 pair and SRCU pair (golden order = real
    start_kernel order init/main.c:1173/:1182/:1185). mb25 split into
    mb25_console_announce + mb25_srcu_announce for the interleave; mb14
    returns the sizing pair. Window checker grew to the 23-line
    anchor-assembled sequence (anchor order enforced). hash-entries
    boot-override tokens (mhash/mphash/dhash/ihash_entries=, namespace
    .c:49-61, dcache.c:3492, inode.c:2649) fail loud (B-26-3). Boot
    matrix x8 (image 8d27deb6) 16/16 DIFF-PASS; synthetic checker
    validation x4 pre-gate; workspace 73, clippy baseline 8, no_std
    clean. Design §7 (citations + config pins + boundaries B-26-1..4).
    Evidence docs/evidence/mb26-pid-security-vfs-20261218/. NEXT:
    L95-96 (Kernel command line echo + printk log-buffer data+meta
    arithmetic — pin LOG_BUF_LEN + prb_desc/printk_info sizes) and the
    L94 percpu Embedded decision (image-specific: chunk geometry
    follows THIS image's per-cpu areas — likely stays a documented
    deferral with the setup_percpu line L93); then the deferred-window
    map refresh (L118-130 hpet/calibration, L138-140 smpboot, L143-151
    — timekeeping/SMP slices).
    **M-B.27 (cmdline echo + log-buffer window) LANDED 2026-12-18**:
    golden L95-96 emitted by mb27_cmdline_logbuf (flag-gated, after
    mb18f3, before mb14 — golden order = real init/main.c:1036/:1058
    < :1059). L95: saved_command_line = runtime zeropage cmdline
    verbatim (CONFIG_CMDLINE_BOOL/BOOT_CONFIG unset pins); wrap
    threshold IDEAL=998 derived from CONFIG_CMDLINE_LOG_WRAP_IDEAL_LEN
    1021 (B-27-1 fail loud). L96: 262144 (1<<18) + 917504 (descs
    262144>>5 = 8192 x (prb_desc 24 + printk_info 88 — struct-derived,
    dev_printk_info 16+48)) = 1179648; log_buf_add_cpu gate derived
    (3<<12 = 12288 <= 131072 → no resize; crossing it = B-27 fail
    loud); log_buf_len= override fail loud (B-27-2). NEW checker
    check_cmdline_logbuf.py ([1] token policy: golden tokens position-
    exact + trailing ferrinux.* extras only; [2] byte-identical). Boot
    matrix x8 (image 496b8198) **20/20 DIFF-PASS** (reg x4 + flag x4 x
    {meminfo,zonemap,rcu_window,cmdline_logbuf}); workspace 73, clippy
    baseline 8, no_std clean. Design §8 (+ the L93-L94 position note:
    L93 setup_percpu line = derivable NEXT; L94 percpu Embedded stays
    IMAGE-SPECIFIC deferral — comparing it compares two images'
    internals). Evidence docs/evidence/mb27-cmdline-logbuf-20261218/.
    NEXT: the setup_percpu line (golden L93 — NR_CPUS:64/
    nr_cpumask_bits:4/nr_cpu_ids:4/nr_node_ids:1 derivation + print
    site); then the deferred-window refresh (L118-130 hpet/calibration
    = timekeeping slice; L138-140/143-151 = smp/time slices; L119-120
    "Memory:" predecessors noted).
    **M-B.28 (the setup_percpu announce) LANDED 2026-12-18**: golden
    L93 emitted by mb28_setup_percpu_announce (flag-gated, immediately
    before mb27; setup_percpu.c:111-118 + pr_fmt :26). Derived:
    NR_CPUS=64 (config pin); nr_cpumask_bits = nr_cpu_ids via the
    UNCONDITIONAL cpumask.h:79 alias (no CPUMASK_OFFSTACK branch in
    this baseline — verified); nr_cpu_ids=4 (pinned VM); nr_node_ids=1
    (setup_nr_node_ids mm_init.c:1710-1717). check_cmdline_logbuf.py
    extended: hard-check [3] byte-identical + precedes the cmdline
    echo. L94 "percpu: Embedded" stays the §8 image-specific deferral
    (B-28-1). Boot matrix x8 (image 55e007e4) **20/20 DIFF-PASS**;
    workspace 73, clippy baseline 8. Design §9. Evidence docs/
    evidence/mb28-setup-percpu-20261218/. NEXT (in-window order):
    **M-B.29 = golden L118-L121** (ACPI Core revision %08x constant;
    hpet clocksource triple via the rust/clocksource core arithmetic —
    mask 0xffffffff, hpet_rate 10 MHz pinned, the SAME
    clocks_calc_max_nsecs that produced the verified jiffies triple →
    19112604467; "APIC: Switch to symmetric I/O mode setup" + "..TIMER:
    vector=0x30 apic1=0 pin1=2 apic2=-1 pin2=-1" constant legs).
    DEFERRED (TSC-frequency-dependent — needs the frequency source
    before derivation): L122 tsc-early triple, L123 BogoMIPS/lpj.
    L124-130 (TLB entries/mitigations/FXSAVE) = CPUID/feature-flags
    slice; L138-140 + L143-151 = smp bringup + perf + timer-migration
    slice (secondary CPU bringup incl. the out-of-order ts
    calibrate_delay_direct lines L147-149).
    **M-B.29 (the ACPI/HPET/APIC window) LANDED 2026-12-18**: golden
    L118-L121 emitted by mb29_apic_hpet_window (flag-gated, after the
    mb25 console pair, before mb26 — golden order = real init order).
    L118: %08x ACPI_CA_VERSION 0x20260408 (acpixf.h:15; bus.c:1272).
    L119: CORRECTION to the M-B.28 NEXT note — the QEMU HPET pin is
    100 MHz (capability period 10^7 fs, hw/timer/hpet.c
    HPET_CLK_PERIOD 10 ns), NOT 10 MHz: sec 42 → clocks_calc_mult_shift
    (mirror added to rust/clocksource, 3 hand-traced legs) → mult
    2684354560 shift 28, maxadj 295279001, max_cycles = mask, the
    verified clocks_calc_max_nsecs leg → 19112604467 (exact). L120:
    literal APIC_SYMMETRIC_IO string (apic.c:1381). L121:
    ISA_IRQ_VECTOR(0) 0x30 (irq_vectors.h:44; irqinit.c:80-88,
    vector.c:526) + MADT pins apic1=0 pin1=2 (q35 ISA-IRQ0→GSI2
    override; find_isa_irq_pin io_apic.c:635) + ioapic_i8259 {-1,-1}
    (io_apic.c:1270; no mp_ExtINT source). Gates B-29-1..4: cmdline
    tokens acpi=off/acpi_noirq/hpet=disable/nohpet/noapic/nolapic +
    HPET period sane range → fail loud. check_rcu_window.py anchors
    +4 → 27-line sequence (golden-vs-golden rcu_window "self-test" is
    inherently FAIL — golden window carries the 21 unmodeled lines;
    documented). Boot matrix x8 (image 0f1cc005) **20/20 DIFF-PASS**;
    workspace green (+2 clocksource tests), clippy baseline 8. Design
    §10. Evidence docs/evidence/mb29-acpi-hpet-apic-20261218/.
    NEXT (in-window order): L122-123 stay DEFERRED (TSC-frequency
    source derivation first — the tsc-early triple + BogoMIPS/lpj
    both key on tsc_khz); **M-B.30 candidate = L124-L130 the CPUID
    slice** (L124-125 "Last level iTLB/dTLB entries" —
    print_cpu_info/get_tlb_states arch/x86/kernel/cpu/common.c:910/
    :913, decode CPUID 0x80000005/0x80000006 AT RUNTIME like the
    baseline — no pasted 512/255/127; L126 mitigations line =
    spectre_v2/meltdown feature-flag decode; L127-130 the mitigation
    detail + FXSAVE lines); then L138-140 smpboot CPU0 (CPUID family/
    model/stepping + brand string 0x80000002-4 — runtime CPUID,
    "AMD QEMU Virtual CPU version 2.5+ (family: 0xf, model: 0x6b,
    stepping: 0x1)") + Performance Events line; then L143-151.
    **M-B.30 (the last-level TLB entries pair) LANDED 2026-12-18**:
    golden L124-L125 emitted by mb30_tlb_entries_window (flag-gated,
    after mb29, before mb26 — golden order). FULLY runtime-derived:
    cpuid_leaf (the payload's first inline cpuid — native_cpuid
    mirror, cpuid/api.h:26; LLVM reserved-rbx restored via the full
    64-bit xchg dance) + the cpu_detect_tlb_amd branch mirror
    (amd.c:1205-1253: vendor gate, __x86_family/__x86_model decode
    arch/x86/lib/cpu.c:8-25, extended_cpuid_level leg common.c:1061,
    leaf-6 512/512, family-0F leaf-5 SAME-variable reload before the
    2M legs — the subtle C dataflow preserved, dead stores elided,
    4M = 2M>>1, 1GB never written = 0). Zero pasted constants;
    derived sextet = golden (512/255/127 + 512/255/127/0) byte-exact
    + the silent verification pass re-checks it. B-30-1 vendor-drift
    fail loud. check_rcu_window.py +2 anchors → 29-line sequence.
    Boot matrix x8 (image 491082d7) **20/20 DIFF-PASS**; workspace
    green, clippy baseline 8. Design §11. Evidence docs/
    evidence/mb30-tlb-entries-20261218/. NEXT (in-window order):
    L126-L130 (mitigations line L126 bugs.c:153 pr_cont chain +
    Spectre V2 Retpolines L127 + Spectre V1 L128 (bugs.c:1029 table)
    + SpectreRSB L129 (:2027) + "x86/fpu: x87 FPU will use FXSAVE"
    L130 xstate.c:820) = the CPU-feature/CONFIG decode slice — the
    biggest remaining in-window block; the L122-123 TSC pair stays
    deferred (tsc_khz source). Then the smpboot L138-140 slice
    (CPU0 brand via CPUID 0x80000002-4 + family/model/stepping —
    runtime CPUID; Performance Events virtualization leg) emitted
    between mb26 and mb25_srcu.
    **M-B.31 (the smpboot CPU0 announce) LANDED 2026-12-18**: golden
    L138 emitted by mb31_smpboot_cpu0 (flag-gated, after mb26, before
    mb25_srcu — golden order). Runtime-derived: get_model_name mirror
    (CPUID 0x80000002-4 + the exact trim) — the pinned-QEMU brand is
    "QEMU Virtual CPU version 2.5+" (29 bytes, NO "AMD"; the golden's
    leading "AMD " is print_cpu_info's VENDOR PREFIX leg, strstr
    fails on the raw brand → c_vendor "AMD " prepended — anatomy
    proven by the runtime BRANDRAW leaf dump, see evidence README
    debug trace) + the lib/cpu.c family/model/stepping decode →
    0xf/0x6b/0x1 + the stepping||cpuid_level guard. First attempt
    self-caught via its own verification pass (wrong verification
    constant; the golden line never mismatched). B-31-1 no-brand
    VM-drift fail loud. check_rcu_window.py +1 anchor → 30-line
    sequence. Boot matrix x8 (image e39cc9d6) **20/20 DIFF-PASS**;
    workspace green, clippy baseline 8. Design §12. Evidence docs/
    evidence/mb31-smpboot-cpu0-20261218/. NEXT: **M-B.32 = golden
    L126-L130** the mitigations+FPU slice — L126
    cpu_print_attack_vectors (bugs.c:151-175: the 4
    cpu_attack_vector_mitigated legs + the smt_mitigations state),
    L127 Spectre V2 Retpolines (CONFIG_RETPOLINE + the AMD
    select_spectre_v2 leg), L128 Spectre V1 (bugs.c:1029 state
    table), L129 SpectreRSB RSB-filling (:2027), L130 "x86/fpu: x87
    FPU will use FXSAVE" (xstate.c:820 + the FXSR/XSAVE CPUID decode;
    the golden says FXSAVE — the guest leaf bits decide). L122-123
    tsc pair + L139-140 stay deferred (MSR-probe/tsc_khz domain).
    **M-B.32 (the mitigations + FPU window) LANDED 2026-12-18**:
    golden L126-L130 emitted by mb32_mitigations_fpu_window
    (flag-gated, after mb30, before mb26 — golden + real order).
    Mirrors cpu_select_mitigations (bugs.c:3281-3370) + fpu__init_
    system_xstate (xstate.c:808-823): L126 cpu_print_attack_vectors
    (attack_vectors[] kernel/cpu.c:3193-3198 — GUEST_* legs =
    IS_ENABLED(CONFIG_KVM) = FALSE in the pinned config; smt AUTO
    :3234); L127 SPECTRE_V2 bug SET (the AMD family-0xF whitelist row
    carries no NO_SPECULATION/NO_SPECTRE_V2) + AUTO→!EIBRS(runtime
    leaf 7 EDX.27 CLEAR)→RETPOLINE (MITIGATION_RETPOLINE=y); L128
    SPECTRE_V1 AUTO (MITIGATION_SPECTRE_V1=y) string; L129 the
    SpectreRSB RSB-filling line (select_rsb_mitigation RETPOLINE
    case); L130 FPU(EDX.0) present + XSAVE(ECX.27) ABSENT + FXSR
    (EDX.24) SET → "x87 FPU will use FXSAVE". Feature bits READ AT
    RUNTIME via cpuid_leaf (leaf 0 vendor gate, leaf 1, leaf 7);
    family-0xF + vendor gates fail loud (B-32-1, with the
    mitigations=/spectre_v2=/nospectre_v1 cmdline token gates).
    B-32-2 documented: the ARCH_CAP MSR merge leg of IBRS_ENHANCED
    needs #GP-recovery infra (golden witnesses zero contribution;
    same deferred domain as L122-123/L139-140). check_rcu_window.py
    +5 anchors → 35-line sequence. Boot matrix x8 (image cd7ce71f)
    **20/20 DIFF-PASS**; workspace green, clippy baseline 8. Design
    §13. Evidence docs/evidence/mb32-mitigations-fpu-20261218/.
    NEXT: **M-B.33 = golden L143-L151** the smpbringup slice — L143
    "Timer migration: 1 hierarchy levels; 8 children per group; 1
    crossnode level" (kernel/time/timer_migration.c
    tm_hierarchy_init print — derive levels from nr_cpu_ids/node
    topology), L144 "smp: Bringing up secondary CPUs ..." + L149
    "smp: Brought up 1 node, 4 CPUs" (kernel/smp.c smp_init;
    nodes/num_cpu_ids VM-pinned), L145 "smpboot: x86: Booting SMP
    configuration:" + L146 ".... node  #0, CPUs:      #1 #2 #3"
    (arch/x86/kernel/smpboot.c print_smp_config), L151 "Total of 4
    processors activated (38112.37 BogoMIPS)" — the BogoMIPS value is
    host/tsc-keyed (calibrate_delay) → likely FAIL-LOUD boundary or
    documented deferral like L122-123; L147-L148 calibrate_delay_
    direct drop lines same deferral domain. Derive the split from
    baseline source; start with the four deterministic lines.
    **M-B.33 (the smpbringup window) LANDED 2026-12-18**: golden
    L143/L144-L146/L150 emitted by mb33_smpbringup_window
    (flag-gated, after mb25_srcu, before Memory — golden order).
    FIRST RUNTIME-ENUMERATED-TOPOLOGY window: legacy RSDP walk
    (tbxfroot mirror: EBDA *(u16*)0x40E<<4 + [0xE0000,0x20000), step
    16, 20/36-byte checksums) → XSDT → MADT LAPIC enumeration
    (acpi_parse_lapic legs; 4 CPUs identity-pinned; SRAT
    single-domain pin → 1 node). L143 tmigr_init arithmetic
    (cpulvl=DIV_ROUND_UP(order_base_2(4),3)=1, nodelvl=0); L144/L150
    smp_init prints + str_plural; L145/L146 the announce_cpu leg
    (node_width/width padding legs compose the six spaces before #1
    byte-exactly — NOT print_smp_config). B-33-1 fail-loud: walk
    failures, disabled/x2apic entries, non-identity APICs, multi-node
    SRAT, nr_cpus=/maxcpus=/possible_cpus=/nosmp tokens,
    verification pass 4/1. B-33-2 documented: the calibrate drops
    L147-L149 + BogoMIPS L151 — goldens DISAGREE among themselves
    (38112.37/31446.54/34505.41/32165.96) → shared calibration/
    timing-deferral domain. check_rcu_window.py +5 anchors → 40-line
    sequence. Boot matrix x8 (image d039c651) **20/20 DIFF-PASS**;
    workspace green (73), clippy baseline 8. Design §14. Evidence
    docs/evidence/mb33-smpbringup-20261218/. NEXT: **M-B.34 = the
    post-Memory slice golden L153+** — L153 "devtmpfs: initialized"
    (fs/devtmpfs.c — deterministic), L154 posixtimers hash table
    entries (posix-cpu-timers.c: hash table sizing — derive from
    nr_cpu_ids: 2048/order 3/32768 linear), L155 futex hash table
    entries (kernel/futex/core.c futex_hashsize: 1024/65536 bytes on
    1 NUMA nodes/64 KiB linear — derive from nr_cpu_ids + nodes),
    L156 PM: RTC time (wall-clock → NONDETERMINISTIC, deferral),
    L157 NET: Registered PF_NETLINK/PF_ROUTE (net/ core family
    registration order), L158-159 audit (audit=0 default:
    "initializing netlink subsys (disabled)" + the state=initialized
    line carries a wall-clock timestamp → split: L158 deterministic,
    L159 deferred or emitted WITHOUT timestamp? line anatomy: the
    audit timestamp is the record's own stamp field… verify which
    field carries it). Check golden-stability across the four goldens
    FIRST for every candidate, derive from baseline source (kernel/
    posix-cpu-timers.c posix_cpu_timers_init, kernel/futex/core.c
    futex_init, net/socket.c net_hotinit/protocol registration,
    kernel/audit.c audit_init), split deterministic vs host-variant,
    then implement.
    **M-B.34 (the post-Memory initcalls window) LANDED 2026-12-18**:
    golden L153-L155/L157-L158/L160-L161 emitted by
    mb34_post_memory_window (flag-gated, immediately after Memory —
    golden order). Reuses the ACPI walk (refactored into shared
    acpi_topology()): posixtimers 2048/order3/32768/linear (explicit
    numentries 512*ncpus + low==high leg + fixup_hashdist()
    single-N_MEMORY-node → linear); futex 1024/65536/1-node/64KiB/
    linear (256*ncpus/nnodes + cacheline-64 bucket + order ≤ MAX_
    PAGE_ORDER 10); netlink PF_NETLINK/PF_ROUTE via pf_family_names;
    audit "(disabled)" = static audit_default AUDIT_OFF leg (AUDIT-
    SYSCALL does not default it on); thermal step_wise single-table;
    cpuidle menu = postcore link-order first + rating 20 vs haltpoll
    9. B-34-1 tokens audit=/hashdist=/futex_hashsize=/cpuidle +
    composed-sizing verification. B-34-2 documented: L156 RTC + L159
    audit-2000 wall-clock lines (goldens diverge) join the deferred
    domain. check_rcu_window.py NEW SECTION [4]: post-Memory window
    [Memory → "ACPI: 1 ACPI AML tables"], 7 anchors, replacement
    tail == sequence (strict); first draft self-caught the
    timestamped FERRINUX marker counted as a tail line (fixed). Boot
    matrix x8 (image 97857ac8) **20/20 DIFF-PASS**; workspace green
    (73), clippy baseline 8. Design §15. Evidence docs/evidence/
    mb34-postmemory-20261218/. NEXT: **M-B.35 = golden L162-L175**
    the PCI/MTRR/kprobes/HugeTLB/_OSI slice (all lines verified
    byte-STABLE across the four goldens): L162-163 PCI: ECAM (MCFG
    ACPI table runtime walk — extends acpi_topology precedent:
    ECAM base 0xb0000000 size 0x10000000 domain 0000 bus 00-ff +
    the E820-reserved check leg), L164 "PCI: Using configuration
    type 1 for base access" (arch/x86/pci/direct.c probe leg),
    L165-169 the five mtrr: lines (arch/x86/kernel/cpu/mtrr/
    main.c mtrr_ap_init/generic state consistency prints — derive
    the QEMU-CPU inconsistent-MTRR legs), L170 kprobes:
    jump-optimization (CONFIG_KPROBES_ON_FTRACE leg,
    kernel/kprobes.c init_kprobes?), L171-172 HugeTLB (registered
    2.00 MiB + 28 KiB vmemmap — mm/hugetlb.c hstate init:
    hugepage shifts from config + hugetlb_vmemmap sizes), L173-175
    the three ACPI: Added _OSI(...) lines (drivers/acpi/osl.c
    acpi_os_initialize interface strings — exact literals). Derive
    from baseline source, split any host-variant legs, implement +
    extend checker [4] anchors.
     **M-B.35 (the device-probe window) LANDED 2026-12-18**: golden
     L162-L164/L170-L175 emitted by mb35_device_probe_window
     (flag-gated, after mb34, golden order; 9 lines). ACPI walk
     refactored into shared acpi_rsdp/acpi_root/acpi_find_table;
     RUNTIME MCFG walk -> ECAM print pair with pci_mmconfig_alloc's
     res = addr + PCI_MMCFG_BUS_OFFSET(bus) (bus<<20, pci_x86.h:193
     - 1 MiB/bus; FIRST DRAFT used 256MiB/bus -> wrong res_end ->
     the fail-loud e820-coverage sentinel self-caught it in smoke,
     fixed + re-verified); %pR = hash010llx (mem_spec width-10);
     the E820-check leg gated on dmi_bios_year()<2016 via a REAL
     SMBIOS "_SM_" scan (F-segment anchor + header checksum +
     type-0 string #3 year, absent -> -1) + e820 RESERVED(2)
     coverage of [res_start,res_end] over the zeropage table; L164 =
     the REAL pci_check_type1 port probe (new inl; CF8 readback +
     sanity dword; dword ports proven by the reference boot);
     kprobes OPTPROBES once-print; HugeTLB pair = string_get_size_2
     mirror ("2.00 MiB", rounding[500,50,5]) + vmemmap 512*64-4096
     = 28 KiB (sizeof(struct page)=64,
     HUGETLB_VMEMMAP_RESERVE_SIZE=4096); _OSI triple from osi.c
     static table order. B-35-1 tokens pci=/hugepages/osi=/memmap= +
     MCFG/DMI/e820/conf1/composed-firmware gates. B-35-2
     documented: L165-169 the five mtrr: lines = smp_changes_mask
     per-AP MSR comparisons (generic.c:727-745) - cross-CPU,
     single-context payload cannot; joins the MSR-probe/tsc deferred
     family. checker [4] 7->16 anchors. Boot matrix x8 (image
     e8f14f83) **20/20 DIFF-PASS**; workspace green (73), clippy
     baseline 8. Design S16. Evidence docs/evidence/
     mb35-device-probe-20261218/. NEXT: **M-B.36 = the post-AML-
     tables window** (28 lines after end anchor "ACPI: 1 ACPI AML
     tables" - verified: 27/28 byte-STABLE across all four goldens;
     the memory-size-dependent lines are the q35 host-bridge _CRS
     legs, one per golden: 32-bit window start =
     round_up(ram_below_4g, 128MiB) [0x10000000/0x20000000/
     0x80000000] ending 0xafffffff, 64-bit prefetch window a fixed
     32G span above the top of RAM [0x100000000/0x180000000 ...] -
     derive both at runtime from the e820 map/QEMU formula). Plan:
     build the MINIMAL AML NAMESPACE PARSER (DSDT preamble/
     namestring/scope/device/_HID/_CRS static-descriptor decode -
     the infrastructure the whole ACPI device model needs) + FADT
     walk + GPE enable count; deterministic first: L178 Interpreter
     enabled (acpi_enable_subsystem), L180 Using IOAPIC
     (acpi_irq_model via MADT), L181/182 the two host-bridge-usage
     prints, L183 Enabled 2 GPEs (FADT GPE0 block), L184 PCI Root
     Bridge [PCI0] (DSDT namespace PNP0A08) + the 6 root bus
     resource lines; then the pci_bus device-probe lines (REAL ECAM/
     conf1 config reads, BAR sizing) as the next unit; the four
     _OSC-evaluation lines (platform mask [002a7eee], acpi
     PNP0A08:00 supports/does-not-support/now-controls + OS native
     features) need AML METHOD EXECUTION - derive an interpreter-
     subset plan vs a documented deferral (never hardcoded) during
     the milestone. Extend the checker with a NEW SECTION [5] over
     this window (end anchor TBD from the stable segment).
     **POLICY CORRECTION 2026-12-18 (AGENTS.md discipline amendment):
     this unit executes as M-B.36-F — FUNCTIONAL-FIRST: the window is
     derived only from a live AML namespace parse + static _CRS
     resource decode of the VM's real DSDT/FADT/MADT inside the
     payload (grammar fully decoded 2026-12-18 vs QEMU 11.1.4
     AmlBuilder + frozen-tree acpi_ps_get_next_package_length
     4-bit-byte0 PkgLength semantics); no size formulas or constants;
     _OSC lines stay deferred pending AML interpreter.**
     **M-B.36-F (ACPI-load/namespace/PCI-root window) LANDED
     2026-12-18**: golden L176 + L178-L184 + L188-L195 (16 modeled
     lines; the resource-window line set is SIZE-dependent -
     0x10000000/0x20000000/0x80000000 32-bit starts, qword
     0x100000000.../0x180000000... - ALL parsed from EACH boot's
     live _CRS: no formulas, no constants). New crate
     **rust/acpi-parse** (no_std, deny(warnings); 12 differential
     host tests vs FOUR live-VM DSDT+FADT fixtures with capture
     provenance): tbxfroot RSDP scan/validation, root-table walk +
     FADD special-casing, tbfadt conversion (offsets COMPILED from
     the frozen tree's actbl.h offsetof, not memorized),
     psargs/psloop namespace builder (PkgLength widths incl the
     byte0-bits[3:0] multi-byte encoding, ACPI-1.0 strings at
     rev<2, ACPICA Field-attach + NamedField-node semantics),
     rsaddr/rsmisc resource-descriptor decode, hwxface _Sx_
     validity; namespace reconciled against an independent offline
     walker (279 entries; per-kind totals identical across all 4
     sizes). Payload mb36f_acpi_window(zp) (flag-gated, after
     mb35): tables_loaded (DSDT + checksum-valid SSDT/PSDT/OSDT,
     each ACTUALLY namespace-parsed into the live flat namespace);
     sleep mask from root _S1_.._S5_ Packages (hwxface count/
     integer-element tests); MADT IOAPIC entry count -> "Using
     IOAPIC"; crs/e820 legs from the real DMI year + CPUID
     0x80000008 phys_bits (iomem_resource.end); GPE count from a
     namespace \_GPE._Exx/_Lxx scan bounded by the FADT gpe0_count
     (GAS-bit_width/legacy-length supersession), %02X uppercase;
     root bridge = node with _HID int 0x080ad041 (EisaId
     "PNP0A08", witnessed by golden's own L185) + _SEG + the _CRS
     bus window; resources = _CRS order minus bus (0x310 type
     mask) minus cf8 (resource_is_pcicfg_ioport), validate legs
     (non-addressable/union = panic), coalesce contiguous (same
     flags, end+1==start), bus appended LAST; %pR mirror =
     lib/vsprintf resource_string (io min-4/mem min-8 digits
     EXPANDING past 32-bit, bus plain, " window" iff info bit0 ==
     ACPI_PRODUCER = 0x00 per acrestyp.h:114 + the rsaddr.c:185
     1BITFLAG move - NOT the informal "1=producer" reading).
     B-36-1 fail-loud gates (tokens acpi=/pci=/noapic/noacpi,
     bad checksums, reduced-hw, missing DSDT, SSDT parse failure,
     no MADT/IOAPIC, GPE1 populated, _E+_L collision, "Ignoring"
     year combos, _CRS errors, root != 1, overlap/non-addressable
     windows, domain/bus width overflow). B-36-2 DEFERRED pending
     the AML interpreter (NOT emitted, per-line obligations in
     the classification doc): L177 platform _OSC mask, L185-L187
     acpi PNP0A08:00 _OSC trio, L196 OS native features. Checker
     check_rcu_window.py: [4] tail cut at the L176 anchor; NEW
     [5] 16-line anchor-assembled window (the 7 resource lines
     anchored as consecutive-run take=7). Removed the TEMP
     ferrinux.dump36 table dumper (fixture extraction tool,
     superseded by the runtime parser). Boot matrix x8 (image
     c1fee6cd) **20/20 DIFF-PASS** - the [5] windows are
     byte-identical per size while DIFFERING across VMs, proving
     the functional derivation; workspace green (73 suites +
     acpi-parse 12/12), kernel clippy at the 8-warning baseline,
     x86_64-unknown-none check clean. Classification: **PARTIAL
     MODEL** - derivations functional over live tables, but the
     AML interpreter, _OSC negotiation and the real
     pci_host_bridge/pci_bus lifecycle behind L178/L179/L184-195
     remain the binding integration obligations (M-B.37-F+).
     Design S17. Evidence docs/evidence/
     mb36f-acpi-window-20261218/. NEXT: **M-B.37-F = the
     functional PCI host-bridge + bus-0 enumeration unit** (real
     ECAM/conf1 config reads, BAR sizing, the L196+ device-line
     family; pin the next stable golden window across the four
     goldens before starting).
     **M-B.37-F (PCI host-bridge/bus-0 enumeration window) LANDED
     2026-12-18**: golden L197-L216 (20 lines; re-pinned first: the
     span between the OS-native-features anchor and the last
     1f.3-BAR4 line is byte-identical across all four goldens -
     SeaBIOS pins device BARs low, RAM-size independent) emitted by
     mb37f_pci_enumeration_window() (flag-gated, after mb36f). THE
     FIRST UNIT DRIVING REAL HARDWARE CONFIG TRAFFIC: conf1
     accessors mirror direct.c pci_conf1_read/write incl.
     PCI_CONF1_ADDRESS bus<<16 | devfn<<8 | reg&~3 (direct.c:18-19 -
     the FIRST DRAFT used devfn<<11, which aliases device N to 8N on
     the wire: only slot 0 answered; isolated in ONE smoke boot by a
     TEMP slot-1-liveness re-probe (ffffffff BEFORE any writes,
     exonerating the BAR-sizing sequence instantly) + the window
     diff; fixed, instrument removed, note pinned at conf1_entry).
     Walk: pci_scan_slot/next_fn (root: 32 slots, MFD rule,
     hypervisor_isolated false), presence
     pci_bus_generic_read_dev_vendor_id absent-set {~0,0,0xffff,
     0xffff0000} (RRS 0x0001 sentinel); device line probe.c:2094
     with the set_pcie_port_type cap walk (PCI_FIND_NEXT_CAP TTL 48,
     break pos<64/ALIGN_DOWN4/id 0xff) for the 11-entry PCIe type-
     string table (00:02.0 = cap 0x10 flags>>4=9 RCIEP);
     pci_read_bases sizing (decode disable, per-BAR read-mask-read-
     restore, ROM 0xFFFF0000) + __pci_read_base (possible-error
     zeroing, decode_bar bit0/bit3/type-0b10, masks io 0xfffc
     (IO_SPACE_LIMIT) mem fffffff0, pci_size, upper half consumed
     only when the lower SURVIVES with MEM_64 - the return reads
     res->flags AFTER the fail clear), %pR suffixes 64bit/pref in
     vsprintf order; the video shadow line (fixup.c:394 CLASS shift
     8, vga_default NULL leg, PCI_COMMAND gate, pci_disable_rom
     side-effect, fixed [mem 0x000c0000-0x000dffff]); Extended Tags
     (DevCap bit5 + DevCtl bit8 clear, incl. the WRITE);
     quirk_ich7_lpc 13-id set incl. ICH9_8 2918: ACPI_CNTL 0x44 bit
     0x80 -> PMBASE 0x40/128 "ICH6 ACPI/GPIO/TCO" via
     quirk_io_region (WORD mask, zero silent, claim parent = the
     M-B.36-F merged root IO windows via the new MB36F_ROOT stash,
     else "can't claim" sentinel); GPIO + 4x generic-decode bits
     read live (all 0 here). B-37-1 sentinels: RRS, non-normal
     header on bus 0, class 060400-on-hdr0, pci_size fail (FW_BUG
     leg), BAR5 MEM_64 (stdbars[6] over-read), unclaimed quirk
     region. Checker: DEV_RE device-line anchor, [5] replacement
     tail cut at the first device line, NEW [6] window (first device
     line .. before "ACPI: PCI: Interrupt link") byte-exact vs the
     replacement tail. Boot matrix x8 (image ce4c18d6) **20/20
     DIFF-PASS**, [6] 20/20 byte-identical on all four VMs, [5]
     unaffected; workspace green (75 suites), clippy 8-warning
     baseline. Classification **PARTIAL MODEL** - the observable
     window is COMPLETE (no B-37-2 deferrals inside L197-L216), but
     the pci_dev/pci_bus object lifecycle, resource-tree insertion/
     assignment, pci_init_capabilities legs and vgaarb behind it
     remain binding integration obligations. Design S18. Evidence
     docs/evidence/mb37f-pci-enumeration-20261218/. NEXT: **M-B.38-F
     = the ACPI PCI interrupt-link window (golden L217-L234, the 16
     "ACPI: PCI: Interrupt link ... configured for IRQ" lines:
     DSDT link devices' _CRS/_PRS from the live acpi-parse namespace
     + MADT interrupt-source overrides; re-pin golden stability
     across the four goldens first, the link set may size-gate on
     _PRS/dma resources).**
     **M-B.38-F (ACPI PCI interrupt-link window) LANDED 2026-12-18**:
     golden L217-L232 (16 lines, re-pinned: byte-identical across all
     four goldens; tail anchor "iommu: Default domain type:") emitted
     by mb38f_interrupt_link_window() after mb37f. THE FIRST UNIT
     RUNNING FIRMWARE AML: a pinned evaluator subset executes the live
     DSDT's _STA/_CRS/_DIS programs - LNKA-H IRQs derive from
     IQCR(PRQx)/IQST(PRQx) method CALLS (AML encodes a call as
     NameString immediately followed by the arg) whose PRQx operands
     are 8-bit PCI_Config fields of OperationRegion PCI0.SF8_.PIRQ
     (LPC 00:1f.0 _ADR 0x001F0000, offset 0x60, E-H behind a 32-bit
     ReservedField) read through the SAME conf1 port sequence as
     M-B.37-F (evrgnini device/function=_ADR, bus = root _BBN-or-0
     checked vs MB36F_ROOT); _DIS executes the real
     BitOr(PRQx,0x80,PRQx) PIRQRC disable-bit WRITE. GSIA-H: static
     _CRS ExtIRQ decode (no _STA => 0xF default, bus.c:87-91).
     Baseline legs mirrored: acpi_bus_get_status default, !present
     skip, get_current walk = resources::first_link_irq
     (record-first/validate-whole; mask->lowest bit; ExtIRQ
     interrupts[0]; blanks pass; none => still prints IRQ 0;
     malformed => fail loud), UNCONDITIONAL configured-print (result
     ignored, acpi_strict=0), disabled-line iff !enabled, _DIS eval,
     bid trailing-_ trim. Region namestring = MultiNamePrefix 2f +
     SegCount + NameSegs resolved by the acpi_ns_lookup scope-chain
     walk. Two first-draft bugs caught pre-landing by a HOST
     EVALUATOR REPLICA with per-Err-site line tracing
     (acpi-parse/examples/eval38.rs, untracked dev tool) after a TEMP
     ferrinux.link38dbg stage instrument localized the first smoke
     failure to LNKA._STA: (a) MultiName SegCount byte not skipped ->
     region NameSegs misaligned; (b) Return(Buffer) leaked the
     callee's buffer-slot index past the callee frame death -> empty
     _CRS. Both fixed + verified on the replica; instruments removed.
     Crate: acpi-parse NsEntry.method()/region_info()/field_info()
     retained payloads + resources::first_link_irq + 4 new tests (16
     total). Checker: [6] replacement tail re-cut at the first link
     anchor, NEW [7] window (first link line .. before "iommu: Default
     domain type:") byte-exact vs the replacement tail. Boot matrix x8
     (image e92c9a79) **20/20 DIFF-PASS**, [7] 16/16 byte-identical on
     all four VMs (LNK 10,10,11,11,10,10,11,11 from the VM's live
     PIRQRC registers; GSI 16..23), [6] unaffected; workspace green
     (75 suites), kernel clippy 8-warning baseline. Classification
     **PARTIAL MODEL** - window values FUNCTIONAL (live AML subset +
     live conf1), while the full ACPICA interpreter, ACPI scan/bus
     lifecycle and pci_link irq-creation/routing (_SRS/_PRS usage,
     acpi_penalize_smi_irq) remain binding obligations. Design S19.
     Evidence docs/evidence/mb38f-interrupt-link-20261218/. NEXT:
     **M-B.39-F = re-pin the next golden window after L232: the
     "iommu: Default domain type: Translated" + "iommu: DMA domain
     TLB invalidation policy: lazy mode" pair (L233-L234) plus the
     stable span that follows (SCSI subsystem initialized, ACPI: bus
     type USB registered, ...) - derive the producer chain from the
     frozen tree (drivers/iommu/ default-domain-type + policy
     selection) and re-pin golden stability across the four goldens
     before starting.**
     **M-B.39-F (level-4 initcall window) LANDED 2026-12-18**: golden
     L233-L250 (18 lines/config: the 16-line stable block
     iommu-Default-domain-type .. "PCI: Using ACPI for IRQ routing" +
     the 2 per-VM e820 RAM-buffer lines; ends before the vgaarb
     cluster). THE FIRST UNIT PINNED FROM THE REFERENCE BUILD'S OWN
     INITCALL TABLE: producer order read from
     vmlinux.unstripped .init.data __initcall4_start..5_start (System
     .map bounds; 4-byte relative initcall_entry_t decode) =
     iommu_subsys_init(59) init_scsi(64) usb_init(69) pps_init(73)
     ptp_init(74) alsa_sound_init(84) netlbl_init(102)
     pci_subsys_init(104) - this v7.3.9 places the whole source-level
     subsys cluster at level 4. FUNCTIONAL legs: the e820 RAM-buffer
     lines walk the LIVE MB5A_KERNEL_TABLE through
     e820__reserve_resources_late + ram_alignment (64K/1M/64M) +
     round_up - all four VMs byte-exact, the 4096 VM's third RAM
     entry (0x100000000, aligned) exercises the start>=end skip leg;
     ACPI/PCI gating facts live (MB36F namespace-ready + M-B.37-F
     conf1 raw_pci_ops). iommu lines carry the reference .config
     inputs (# PASSTHROUGH unset, # DMA_STRICT unset -> DMA_FQ
     stringifies "Translated", policy lazy; iommu.c:211-256).
     ANNOUNCE legs (binding obligations): SCSI/usbcore/pps/ptp/ALSA/
     NetLabel (hash 128 = 1<<NETLBL_DOMHSH_BITSIZE(7)). Sentinel
     B-39-1 for iommu= / iommu.passthrough / iommu.strict cmdline
     tokens (baseline suffix + cc_platform_has override legs pinned
     out); shadows: pcibios_allocate_* claim prints,
     reserve_region_with_split, ioapic_insert_resources. Checker: [7]
     replacement tail re-cut at the iommu anchor, NEW [8] window
     byte-exact vs the replacement tail (golden cut = run of window
     prefixes). Boot matrix x8 (image 8801c148) **20/20 DIFF-PASS**,
     [8] 18/18 byte-identical on all four VMs, [6]/[7] unaffected;
     workspace green (75 suites), kernel clippy 8-warning baseline.
     FIRST-SMOKE-EXACT (no debug trail needed). Design S20. Evidence
     docs/evidence/mb39f-l4-initcall-20261218/. NEXT: **M-B.40-F =
     re-pin the next golden window after L250: the vgaarb cluster
     ("pci 0000:00:01.0: vgaarb: setting as boot VGA device" +
     "bridge control possible" + "VGA device added: decodes=io+mem,
     owns=io+mem, locks=none", drivers/gpu/drm/vgaarb.c - the
     pci_sysfs/late-initcall territory: pin the producing initcall
     level + the device-attach chain from the SAME System.map decode
     and re-derive stability across the four goldens before
     starting.**
     **M-B.40-F (VGA-arbitration window) LANDED 2026-12-18**: golden
     L251-L254 (4 lines byte-identical across all four goldens) = the
     vgaarb cluster from vga_arb_device_init - a
     subsys_initcall_sync in this v7.3.9 (level-5 SYNC section; the
     golden prints nothing between the L4 tail and it). FULLY
     FUNCTIONAL DEVICE LINES: the boot VGA device is found by a
     FRESH conf1 bus-0 re-walk (M-B.37-F presence set + next_fn
     rules; pci_is_vga = cfg_l(0x08)>>16 in {0x0300, 0x0001},
     pci.h:794), the owns=io+mem string derives from a LIVE
     PCI_COMMAND word read, and the boot-device/bridge-sharing legs
     mirror drivers/pci/vgaarb.c:63-825 (LEGACY leg selection, empty-
     list "bridge control possible", vga_iostate_to_str legacy
     mask). Sentinel B-40-1 pins out multi-VGA arbitration +
     non-legacy boot-device paths. Debug trail: first draft compared
     cfg_l(0x08)>>8 (0x030000) against 0x0300 - no VGA match, smoke
     printed only "vgaarb: loaded"; fixed to >>16, second smoke
     byte-exact. Checker: [8] tail re-cut at the vgaarb anchor, NEW
     [9] window byte-exact vs the replacement tail. Boot matrix x8
     (image 6d79e9ed) **20/20 DIFF-PASS**, [9] 4/4 on all four VMs,
     [6]-[8] unaffected; workspace green (75 suites), kernel clippy
     8-warning baseline. Design S21. Evidence docs/evidence/mb40f-
     vgaarb-20261218/. NEXT: **M-B.41-F = the HPET +
     clocksource-switch cluster (golden L255-L258: "hpet: 3 channels
     of 0 reserved for per-cpu timers", "hpet0: at MMIO 0xfed00000,
     IRQs 2, 8, 0", "hpet0: 3 comparators, 64-bit 100.000000 MHz
     counter", "clocksource: Switched to clocksource tsc-early") -
     pin the producer chain in arch/x86/kernel/hpet.c (+ the
     hpet_enable/HPET_PROBE timing and the clocksource selection
     owner), determine WHICH initcall level carries the hpet prints
     in the reference System.map (they land AFTER vgaarb's L5s sync
     section - candidates: late_initcall hpet/probe paths), derive
     whether the MMIO/IRQ/MHz facts require LIVE HPET MMIO reads
     (GHET header + comparator period probe) vs pinned constants,
     and re-derive the 4-golden stability span before starting.**
     **M-B.41-F (HPET cluster + boot clocksource switch) LANDED
     2026-12-18**: golden L255-L258 (4 lines byte-identical x4) PLUS
     the pre-existing golden-L66 coverage gap "ACPI: HPET id:
     0x8086a201 base: 0xfed00000" (acpi_parse_hpet; never emitted by
     any earlier window - closed here as the same producer's output).
     Producers pinned from the reference initcall table: hpet_late_-
     init5 + clocksource_done_booting5 in the LEVEL-5 BASE section
     (this build maps source fs_initcall -> level 5; vgaarb's section
     wording corrected to the 4s SYNC run - order unaffected).
     Content FULLY LIVE: ACPI HPET table via acpi_find_table (GAS
     space_id check mirrors boot.c:902, base +44, id +36), rd64
     general capabilities (comparators, period_fs -> MHz with the
     hpet_alloc rounding, 64-bit bit), rd32 Tn_CFG(i) route bits +
     FSB_CAP candidate test, LIVE conditional HPET_CFG global-enable
     write (new wr64 helper), CPUID 0x80000007 EDX[9] ARAT gate,
     ratings-table decision (tsc-early 299 > hpet 250 >
     refined-jiffies 2 > jiffies 1). BOOT-INFRASTRUCTURE BUG found:
     first smoke = silent triple-fault #PF at 0xfed00000 - the live
     CR3 is the DECOMPRESS-BOOT STUB's page tables at 0x118000 and
     the stub's 4 KiB stub_boot_stack (directly above the 6 .pgtable
     pages) had overflowed ~4 KiB into the last PD page, destroying
     the identity mappings of [3.65,4) GiB - latent since the first
     compressed build (no prior unit touched that range); fixed to
     the baseline BOOT_STACK_SIZE 16 KiB (asm/boot.h:36); second
     smoke byte-exact. Checker: [9] tail re-cut, NEW [10] (4-line
     cluster) + [11] (L66 one-liner). Boot matrix x8 (image 80ef80e0)
     **20/20 DIFF-PASS**, [10]/[11] 4/4 on all four VMs; workspace
     green (75 suites), kernel clippy 8. Design S22. Evidence docs/
     evidence/mb41f-hpet-20261218/. **M-B.42-F (pnp resource window)
     LANDED 2026-12-18**: golden L259-L264 (6 lines: system-device
     claim / pnp init / the single MADT-override IRQ line / found-
     count / acpi_pm clocksource / PF_INET). Four fs_initcall legs
     (level-5 BASE): acpi_reserve_motherboard_resources - claim line
     from the LIVE DRAC._CRS over a LIVE-busy iomem model (PCI0._CRS
     MEM windows + IOAPIC/HPET regions; e820 non-BUSY per
     e820.c:1137-1146; DRAC lands in the 0xafffffff/0xc0000000
     window gap - no "Could not reserve"); pnpacpi_init - the pinned
     251-entry drivers/acpi/acpi_pnp.c table vs LIVE _HID/_CID
     (acpi_ex_eisa_id_to_string decode + matching_id 'X'-wildcard
     semantics) -> KBD/MOU/LPT1/COM1 found 4; the override line via
     acpi_dev_get_irqresource (resource.c:763-798) over an mp table
     SYNTHESIZED from the LIVE MADT (OVRs file order, SCI=FADT+0x2E=9
     via acpi_sci_ioapic_setup, legacy identity fill) + LIVE IOAPIC
     pin reads (wr32 select/rd32) + COM1 _CRS 0x18 level/low vs
     table edge/high + Zen-gate false (qemu64); init_acpi_pm_clock-
     source - three LIVE inl(0x608)&0xffffff reads + both abort
     paths sentinel-routed + clocksource-crate
     register_acpi_pm_clocksource(3579545) math (new golden-pin
     test). NET PF_INET = ANNOUNCEMENT MODEL (socket layer OPEN).
     Sentinel B-42-1 (9 cmdline tokens; OVR src>=16/reserved-flag-2;
     gsi coverage/gsi_base/IOAPIC-count/sci>=16; Method or
     undecodable _HID/_CID/_STA/_CRS, Pkg _CID; ExtSysSpace/unknown
     descriptors; IO>=0x100/IRQ legs on claim devices; reduced
     FADT; pmtmr 0/>0xffff; PM-timer inconsistency). Checker NEW
     [12]; boot matrix x8 (image 2faa6e8c) **20/20 DIFF-PASS**,
     window BYTE-EXACT x4, [12] 4/4 on all four VMs; workspace
     green (74 suites/544, +1 test), kernel clippy 8. Design S23.
     Evidence docs/evidence/mb42f-pnp-20261218/. **M-B.43-F
     (net-hashes window) LANDED 2026-12-18**: golden L265-L272 (8
     lines) — THE FIRST MEMORY-SIZE-VARIABLE window (the goldens
     differ across the four VMs; every replacement boot is compared
     against its OWN golden). Tail of inet_init + the af_unix
     fs_initcall slot: "IP idents" (route.c:3776-3786 via ip_init),
     "tcp_listen_portaddr_hash" + "Table-perturb"
     (inet_hashinfo2_init, inet_hashtables.c:1290-1319, perturb =
     fixed 1<<CONFIG_INET_TABLE_PERTURB_ORDER=1<<16), "TCP
     established"/"TCP bind" (tcp.c:5362-5385; bind takes CALLER
     numentries = ehash_mask+1 — auto-sizing skipped), "Hash tables
     configured" (tcp.c:5414), "UDP" (udp_table_init udp.c:3705-3720,
     slot_size 16+32+16=64), and the PF_UNIX announcement
     (af_unix.c:3983 -> socket.c:3352). All six hash lines = ONE
     printer alloc_large_system_hash (mm_init.c:2307-2407) replayed
     by mb43f_hash_sizing/mb43f_hash_common (MB round-up, gated
     adapt-scale, per-2^scale-bytes scale 16/21/17/21, the one-PAGE
     floor — PROVEN by the m256 listen 128->256 leg —,
     roundup_pow_of_two, low/high clamps — PROVEN by the m256 UDP
     low-256 leg —, ilog2/size, linear-branch gate get_order<=10 +
     hashdist-false single-node) over the mb14 nr_kernel_pages
     snapshot; struct sizes pinned (idents atomic_t+u32=8, listen 16,
     perturb 4, ehash 8, bind 2x16=32, UDP slot 64, qspinlock 4).
     Sentinel B-43-1 (thash_entries= / uhash_entries= / hashdist=
     tokens, vmalloc branch, non-pow2 bucketsize). Checker NEW [13];
     boot matrix x8 (image 00ab50da) **20/20 DIFF-PASS**, window
     BYTE-EXACT x4 (each vs its own golden), [13] 4/4, [1]-[12]
     unaffected; workspace green (74 suites/544), kernel clippy 8
     (mb43f added ZERO new lints). Design S24. Evidence docs/
     evidence/mb43f-net-hashes-20261218/. **M-B.44-F
     (sunrpc/PCI-resources run) LANDED 2026-12-18**: golden
     L273-L284 (12 lines; the level-5 BASE tail + the 5s SYNC entry;
     resource-7 line memory-size-variable - per-config golden). Leg
     1: init_sunrpc (sunrpc_syms.c:92 fs_initcall) ->
     init_socket_xprt (xprtsock.c:3724-3736) -> five
     xprt_register_transport prints (xprt.c:116, pinned names
     :3677-3713) = ANNOUNCEMENT MODEL (sunrpc OPEN). Leg 2:
     pcibios_assign_resources (arch/x86/pci/i386.c:358-376) ->
     pci_bus_dump_resources (setup-bus.c:2245, pci_bus_dump_res
     :1727-1739) over the LIVE _CRS-order window list (minus the bus
     descriptor, minus resource_is_pcicfg_ioport acpi.c:495-513,
     coalesced) printed at indices 4..9 = PCI_BRIDGE_RESOURCE_NUM
     (pci.h:136 + pci_bus_resource_n bus.c:78-91 - use-CRS leaves
     slots 0-3 NULL since pci_bus_add_resource list_add_tails only)
     - the SAME list mb37f printed, re-derived LIVE per boot (m256's
     0x10000000-0xafffffff golden leg proves the derivation). Leg 3:
     pci_apply_final_quirks (quirks.c:257-296, fs_initcall_sync -
     the 5s SYNC, vgaarb 4s precedent): fresh conf1 walk of the
     complete bus-0 device set (mb40f walk shape + empty type-1
     secondary ranges), CLS-byte 0x0C fold, "PCI: CLS 0 bytes,
     default 64" (quirks.c:289). Sentinel B-44-1 (pci= / nocrs
     tokens, CLS mismatch, populated secondary buses, nested
     bridges, QNC/vendor kinds, >16 windows). Checker NEW [14];
     boot matrix x8 (image 8bac561c) **20/20 DIFF-PASS**, window
     BYTE-EXACT x4 (each vs its own golden), [14] 4/4, [1]-[13]
     unaffected; clippy 8-baseline zero new lints; workspace green.
     Design S25. Evidence docs/evidence/mb44f-rpc-pci-20261218/.
     **M-B.45-F (initramfs/keyring/workingset run) LANDED
     2026-12-18**: golden L285-L288 (4 lines; the rootfs-level
     initcall entry + the first two level-6 BASE producers, slots
     pinned from the reference System.map; the workingset line
     memory-size-variable - per-config golden). Line 1:
     populate_rootfs (init/initramfs.c:802-808 rootfs_initcall) ->
     unpack_initramfs (:734, BLK_DEV_RAM-off leg) "Unpacking
     initramfs..." = ANNOUNCEMENT MODEL (cpio unpack OPEN). Line 2:
     do_populate_rootfs -> free_initrd_mem - the x86 STRONG
     override (arch/x86/mm/init.c:984-996) free_init_pages("initrd",
     start, PAGE_ALIGN(end)) -> free_reserved_area -> memblock.c:
     959 "Freeing initrd memory: 4K" = FUNCTIONAL over the LIVE
     zeropage ramdisk extent (get_ramdisk_image/size setup.c:
     296-317 - the 1697-byte fixture with PAGE_ALIGN'd end = 1 page
     = 4K; BOOT_CONFIG off -> initrd_mem_end 0). Line 3:
     system_trusted_keyring_init (certs/system_keyring.c:228) =
     ANNOUNCEMENT MODEL (keyring subsystem OPEN). Line 4:
     workingset_init (mm/workingset.c:792-841 module_init -> level
     6) "workingset: timestamp_bits=56 (anon: 51) max_order=N
     bucket_order=0 (anon: 0)" = FUNCTIONAL sizing: EVICTION_SHIFT
     8 = (64-BITS_PER_XA_VALUE 63)+WORKINGSET_SHIFT 1+NODES_SHIFT 6
     (CONFIG_NODES_SHIFT=6)+MEM_CGROUP_ID_SHIFT 0 (CONFIG_MEMCG
     off) -> 56; +SWAP_COUNT_SHIFT 5 (SWP_TB_FLAGS_BITS) -> 51;
     max_order = fls_long(totalram_pages()-1) over the
     memblock_free_all free-range snapshot (memory-minus-reserved
     PFN-aligned sums) + the freed initrd pages (adjust_managed_
     page_count -> totalram_pages_add, page_alloc.c:6524-6529);
     bucket_order[] 0. Sentinel B-45-1 (retain_initrd / keepinitrd
     / initramfs_async= / noinitrd tokens, missing/zero ramdisk,
     zero-whole-page extent, zero totalram; totalram snapshot
     modeled from the CURRENT reserved state - fls bucket proven
     identical at all four geometries). Checker NEW [15]; boot
     matrix x8 (image ef416fa3) **20/20 DIFF-PASS**, window
     BYTE-EXACT x4 (each vs its own golden; the 16/17/19/20
     max_order legs derived LIVE), [15] 4/4, [1]-[14] unaffected;
     clippy 8-baseline zero new lints; workspace 74/544 green.
     Design S26. Evidence docs/evidence/mb45f-initramfs-workingset-20261218/.
     NEXT: **M-B.46-F = the level-6 device-initcall cluster
     (golden L289+: "NFS: Registering the id_resolver key type" +
     "Key type id_resolver registered" + "Key type id_legacy
     registered" (net/sunrpc auth_guid id_resolver key init -
     announcement) + "nfs4filelayout_init/nfs4flexfilelayout_init
     NFSv4 Layout Driver Registering..." (NFS client layout
     announcements) + "9p: Installing v9fs 9p2000 file system
     support" (fs init announce) + "Key type asymmetric registered"
     + "Asymmetric key parser 'x509' registered" (asymmetric_keys
     announce) + "Block layer SCSI generic (bsg) driver version 0.4
     loaded (major 251)" (bsg init - the major number is a
     register_blkdev allocation fact - derive it from the modeled
     blk major-id model or pin it) + "io scheduler mq-deadline
     registered" + "io scheduler kyber registered" (block elevator
     registration announces) + "input: Power Button as
     /devices/platform/LNXPWRBN:00/input/input0" + "ACPI: button:
     Power Button [PWRF]" (acpi button driver over the modeled ACPI
     namespace - FUNCTIONAL device-binding leg possible from the
     MB36F_NS walk) + "Serial: 8250/16550 driver, 4 ports, IRQ
     sharing enabled" + "00:03: ttyS0 I/O:0x3f8 (irq = 4, base_baud
     = 115200) is a 16550A" (8250 driver over the known early-
     console port + the ACPI COM2 device legs)); PIN every producer
     slot from the frozen System.map (level-6 BASE section, the
     mb39f decode) INCLUDING the entries with no golden output,
     pin the level-6 to 6s SYNC and 7 boundaries before choosing
     the window end, and keep the per-producer classification
     (ANNOUNCEMENT vs FUNCTIONAL) explicit** and the still-open
     L65/L67 gap lines.**
     **M-B.46-F (level-6 device-initcall run) LANDED 2026-12-18**:
     golden L289-L305 (17 lines; the level-6 BASE device-initcall
     cluster between workingset_init ffffffff83703794 and the
     level-7 start ffffffff83703b50; window BYTE-IDENTICAL across
     all four goldens - md5-verified). ANNOUNCEMENT MODEL (10
     lines): NFS idmap + id_resolver/id_legacy key types
     (nfs4idmap.c:203 -> key.c:1262 via init_nfs_v46), filelayout/
     flexfilelayout prints (filelayout.c:1141, flexfilelayout.c:
     3220) with blocklayout init SILENT (dprintk-only, :1012),
     9p (v9fs.c:730), asymmetric+x509 (asymmetric_type.c:645), bsg
     (bsg.c:298, **major 251 PINNED** - alloc_chrdev_region down-
     ward-hash artifact, consumer set NOT derivable from modeled
     subsystems, re-derivation duty recorded), elevators (eleva-
     tor.c:531), nvram.c:518 v1.3 (the /dev/nvram char driver),
     drm_connector acpi bus (drm_sysfs.c:87 -> glue.c:40). PARTIAL
     (7 lines): the POWER-BUTTON pair - synthesis decision +
     naming FUNCTIONAL (acpi_bus_scan_fixed iff FADT flags bit4
     CLEAR, live 0x801 [F.10b CORRECTION: live flags are 0x84A5 -
     the 0x801 reading was struct offset 116 = the reset_register
     head; ACPI_FADT.flags is @0x70/112 (actbl.h), fixture-
     validated vs QEMU q35 in docs/design/f10b-button-input.md
     sec.1; bit4 still CLEAR, bit5 (SLEEP_BUTTON) still SET - the
     historical conclusions stand] + DSDT proven button-free by raw-table byte
     scan; bus_id "PWRF" scan.c:1252, hid "LNXPWRBN" :1532 ->
     LNXPWRBN:00 -> input0 print input.c:2440 + button.c:766; the
     synthesized SLEEP button prints NOTHING - golden fact); the
     SERIAL pair - banner PINNED (RUNTIME_UARTS 4, SHARE_IRQ y) +
     FUNCTIONAL pnp leg: mb42f leg-2 pnpacpi walk re-run (live
     order KBD/MOU/LPT1/COM1 -> golden "00:03"), PNP0501 _CRS io
     (0x3f8) + gsi (4) LIVE, 16550A from the LIVE scratch+IIR>>6
     probe (IER save/restore), base_baud = uartclk/16 (uartclk
     1843200 pinned 8250_pnp.c:459), uart_report_port serial_core.
     c:2557 with %lx minimal digits. Sentinel B-46-1 (acpi= /
     noacpi / pnpacpi= / 8250.nr_uarts= / uart8250= tokens, FADT
     bit4 SET or reduced-hw bit10, missing FACP, no/second PNP0501,
     >255 pnp devices, non-legacy gsi, !=1 io/irq legs, COM base !=
     0x3f8, non-16550A probe). Checker NEW [16]; boot matrix x8
     (image e3c00624, matrix mb46f-b), window BYTE-EXACT (2048
     smoke), [16] 4/4, [1]-[15] unaffected; clippy 8-baseline zero
     new lints; workspace 74/544 green. Design S27. Evidence
     docs/evidence/mb46f-level6-devicerun-20261218/.
      ~~NEXT: M-B.47-F (loop/GSI/ahci-ata + net-driver banners,
      golden L306+)~~ **SUPERSEDED 2026-12-19 by the functional-first
      enforcement (AGENTS.md)**: that window is announcement-only work
      (ahci/scsi/e1000e banners await their real subsystems — F.7/F.9/
      F.12 in docs/inventory/08-functional-obligations.md). It was NOT
      implemented; the live hardware facts a temporary debug probe had
      derived before the policy landed (bus-0 inventory, AHCI
      CAP/VER/CAP2/PORTS_IMPL, the full 128-entry live
      \_SB_.PCI0.PRTA routing table, producer source pins) are
      preserved in docs/evidence/functional-track-foundation-20261219/
      so the future functional units do not re-derive them. Execution
      switched to the dependency-ordered functional track; it starts
      at F.1 (real initrd release over the integrated
      memblock+buddy state).**
  Phase 3.2 (decision recorded).
- **2026-12-18 — SOURCE-TREE ALIGNMENT MIGRATION (mandatory architectural
  correction, AGENTS.md "Source architecture (permanent)") — DONE, gates
  IDENTICAL pre/post**: Cargo workspace moved to repo root; every crate
  relocated into the upstream-mirrored hierarchy
  (`arch/x86/kernel/kernel-x86-64|e820|bootparam`, `arch/x86/boot/
  setup.S+setup.ld`, `arch/x86/boot/compressed`, `mm/{memblock,page_alloc
  (pkg buddy),slub,vmalloc,percpu,shrinker}`, `kernel/{time/clocksource,
  rcu,workqueue,locking/spinlock}`, `lib/{rbtree,llist,xarray,list,
  decompress (pkg decompress-gz)}`, `drivers/acpi/acpi-parse`,
  `tools/xtask`); `rust/` now RESERVED (README only); artifacts at root
  `build/` + `dist/` (records still versioned). Full old→new table:
  `maps/upstream-map.toml` `[[path_move]]`; decisions + accident/recovery:
  `docs/design/source-tree-alignment.md`; gates:
  `docs/evidence/tree-alignment-20261218/` (75 suites/548 pass both sides,
  clippy 8+21 both sides, boot matrix 20/20 both sides, oracle re-run
  DIFF-PASS). **HISTORICAL PATH NOTICE**: every `rust/...` path in
  PROGRESS.md, design notes, evidence READMEs and inventory rows written
  before 2026-12-18 is a HISTORICAL path; current paths per the move
  table. M-B.42-F investigation (all window producers pinned; see the
  NEXT block) is COMPLETE; `clocksource::register_acpi_pm_clocksource` +
  golden test landed in kernel/time/clocksource (uncommitted at
  migration time; 8/8 crate tests).
- **2026-12-18b — SOURCE-TREE PLACEMENT CORRECTION (same day, before
  migration-1 landed) — DONE**: `rust/` IS the kernel source-tree root
  (AGENTS.md corrected, updated not appended): `rust/arch/ rust/mm/
  rust/kernel/ rust/lib/ rust/drivers/` + kernel workspace
  `rust/Cargo.toml|Cargo.lock`; repo root = project (docs, maps, tests,
  tools/xtask; root Cargo.toml = project workspace containing ONLY
  tools/xtask; `rust/rust/` mirrors upstream's own rust/ dir — still
  reserved/empty); future kernel-native Kconfig/Kbuild/Makefile/install
  interfaces belong under rust/. 139 git renames; xtask Ctx resolves
  project root + join("rust"); kernel ELF artifacts under rust/target/;
  root+kernel Cargo.lock both versioned; standalone-stub workspace
  exclusion now required at BOTH manifests (Cargo "member of the wrong
  workspace" otherwise — caught by the build gate, fixed same-turn);
  oracle harnesses cd `../../../rust`; fixture relative depths +1;
  guarded 47-file path rewrite + status-map impl_paths + full
  [[path_move]] 2026-12-18b chain. Gates IDENTICAL: tests 74+1 suites/
  544+4 pass (split across the two workspaces by design; same totals),
  clippy per-crate unchanged (payload 8; e820 11 + decompress-gz 7 +
  xtask 2 — historical "21" was a line-count variant, raw 20 at
  d3216c9 too, verified on a scratch worktree), xtask build OK from
  root (image d880e737…), boot matrix 20/20, bootparam oracle
  DIFF-PASS. Evidence: docs/evidence/tree-alignment-20261218/
  corr-gate/; correction record: docs/design/source-tree-alignment.md
  "Correction 2026-12-18b". Uncommitted functional work (clocksource
  acpi_pm +58/+17) deliberately excluded from the migration commit —
  lands with M-B.42-F. **M-B.42-F LANDED 2026-12-18** (same day, on
  top of `89bccf5`): golden L259-L264 byte-exact x4, matrix 20/20,
  checker [12], design S23, evidence mb42f-pnp-20261218 — see the
  work-log entry for the full record. **M-B.43-F LANDED 2026-12-18**:
  golden L265-L272 byte-exact x4 (first memory-size-variable window —
  each boot vs its OWN golden), matrix 20/20 (image 00ab50da),
  checker [13], design S24, evidence mb43f-net-hashes-20261218.
  **M-B.44-F LANDED 2026-12-18**: golden L273-L284 byte-exact x4
  (per-config golden — the m256 resource-7 leg), matrix 20/20
  (image 8bac561c), checker [14], design S25, evidence
  mb44f-rpc-pci-20261218. **M-B.45-F LANDED 2026-12-18**: golden
  L285-L288 byte-exact x4 (per-config golden — the 16/17/19/20
  max_order legs), matrix 20/20 (image ef416fa3), checker [15],
  design S26, evidence mb45f-initramfs-workingset-20261218.
  **M-B.46-F LANDED 2026-12-18**: golden L289-L305 byte-exact
  (17-line level-6 device run, window config-invariant), matrix
  20/20 (image e3c00624), checker [16], design S27, evidence
  mb46f-level6-devicerun-20261218. ~~NEXT: M-B.47-F~~ **SUPERSEDED
  2026-12-19 — functional-first track (see the 2026-12-19 entry and
  docs/inventory/08-functional-obligations.md)**.
- **2026-12-19 — FUNCTIONAL-FIRST CORRECTION (permanent policy, AGENTS.md
  "Functional-first enforcement") — DONE**: the M-B.43-F..46-F units were
  audited against the new rules and confirmed to contain prohibited
  compute-for-log models (initrd page counts without freeing pages;
  hash-table sizing without allocation; registration banners without
  registration). Consequences landed same day: (1) AGENTS.md gained the
  enforcement section + an acceptance clause (announcement models count
  as unimplemented functionality); (2) the in-flight M-B.47-F golden
  window (L306+ loop/GSI/ahci/scsi/e1000e cluster) was CANCELLED before
  implementation — no announcement-only unit is landed anymore; its
  derived live-hardware facts are preserved as evidence
  (docs/evidence/functional-track-foundation-20261219/: bus-0 table,
  AHCI CAP=0xc0141f05/VER=0x10000/CAP2=0/PORTS_IMPL=0 → fabricated
  port_map 0x3f, full 128-entry live PRTA decode, producer source pins,
  the temporary debug-probe source); (3) the full announcement/partial
  audit + dependency-ordered FUNCTIONAL TRACK F.1..F.12 landed in
  docs/inventory/08-functional-obligations.md with the verification
  migration contract (golden windows stay byte-exact, are re-earned
  from functional producers, synthetic derivations deleted only after
  re-earning); (4) sequencing is now derived from the pinned
  start_kernel() call graph, not the golden log. **F.1 LANDED
  2026-12-19** (real initrd release): memblock phys_free of the live
  MB5C_RESERVED initrd extent + the POISON_FREE_INITMEM per-page
  write + per-page order-0 buddy free into the integrated MB11 model,
  the "Freeing initrd memory:" line + the totalram contribution read
  off ACTUAL state (manual `+initrd_pages` arithmetic removed behind
  the identity gate base_after == base_before + freed), buddy-
  membership/conservation/pcp/reuse-probe state gates in the payload,
  2 new host contracts (buddy initrd_free round-trip; memblock extent
  → free-space delta). Image 0fc57af1…, smoke defconfig DIFF-PASS
  [1]-[16], matrix f1-a 20/20 (window [15] re-earned from the
  functional producer), clippy 8-baseline, workspace 74/546. Evidence
  docs/evidence/f1-initrd-release-20261219/. **F.2 LANDED 2026-12-19
  (default-boot leg)**: new crate `rust/kernel/printk` — the pinned
  v7.3.9 printk ringbuffer (bootstrap `_DEFINE_PRINTKRB` facts,
  desc/data reserve+push_tail state machine incl. the reserved-
  descriptor blocker semantics, prb_reserve/commit/read-side +
  catch-up loops, usage_stats, add_to_rb) + the printk.c store/console
  slice (vprintk_store newline/level/facility fill, record_print_text
  with exact C truncation arithmetic, print_time, suppress filter, the
  single-CON_PRINTBUFFER-console legacy_direct flush, log_buf_add_cpu/
  log_buf_len_update); `#[repr(C)]` layout pins prb_desc=24 /
  printk_info=88 (packed flags:5|level:3 byte, dev_info at 24 — the
  917504 meta contract); recorded single-thread reductions documented
  in the crate header (LOG_CONT merge family explicitly out-of-model,
  tracked). Payload: the static ring mirrors the C `__log_buf` statics
  (1.18MB .bss); prb_static_init at rust_main entry; ConsoleOut became
  the record-text builder (vscnprintf-cap semantics; CR machine moved
  to SerialCr); record() → printk_emit = vprintk_store + synchronous
  boot-console flush — the "[    0.000000] " prefix now produced by
  record_print_text/print_time at console-read time (216 call sites
  unchanged); mb27 L96 reads usage_stats() off the LIVE ring + the
  real log_buf_add_cpu(4) no-resize decision (hand-derived arithmetic
  deleted). 14 new host tests (incl. the upstream ringbuffer-KUnit
  data-integrity port); workspace 77 suites/560; payload clippy
  exactly the 8-baseline; image ab0fd818…; smoke defconfig DIFF-PASS
  [1]-[16]; matrix f2-a 20/20 (window [2] check_cmdline_logbuf re-
  earned from the functional producer). Evidence docs/evidence/
  f2-printk-logbuffer-20261219/. NEXT: **F.3 — struct page / zones /
  free_area real objects** (rust/mm/page_alloc + rust/mm/sparse:
  replace the pfn-side shadow with per-page state; managed/totalram
  become real counters; the buddy model consumes page objects;
  mem_init figures from real state).
- **Baseline**: Linux stable **v7.3.9**, commit `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`
  (tag object `a4f8e73382b6758ab356bb445ba5c7a509889f1b`), official kernel.org tarball
  `linux-7.3.9.tar.xz`. Provenance **fully verified** (`docs/provenance.md`):
  sha256 ✔, PGP good signature ✔, git↔tarball byte-identical ✔, tree frozen read-only ✔.
- **Reference checkout**: `/home/jeremy/ferrinux-ref/linux` (read-only, separate
  from this repo's history).
- **Reference build**: x86_64 defconfig BUILD-OK in 86s (gcc 16.2.1, -j24);
  bzImage sha256 `eed554fa…e78d`; record in `docs/reference-builds.md`.
- **Golden capture**: `tests/golden/reference-defconfig-boot.log` +
  `reference-defconfig-boot.meta` — baseline boots under fixed conditions,
  runs init fixture, RAN-TO-END (isa-debug-exit, exit-code formula
  empirically verified: `(v<<1)|1`).
- **Harness validated end-to-end**: `tools/qemu/run_kernel.sh` (q35/qemu64/2048M/4smp,
  `-initrd`, UART-drain fixture, verdict mapping).
- **Inventory**: `docs/inventory/` regenerated with all fixes (96,006 files +
  102 symlinks = 96,108 = `git ls-files`; 43,906,836 lines; 21 arches;
  21,560 Kconfig symbols; 4,215 KUnit registrations).
- **Next dependency-ready tasks**:
  1. M-B.5 sub-units per the design note: M-B.5a DONE (e820 processing);
     M-B.5b DONE (sanitize rebuild, deviation #1 resolved); M-B.5c DONE
     (reservation model + Memory: accounting, opt-in emission) + trim
     C-oracle leg DONE (addendum); M-B.5d IDT bridge (decision recorded:
     deferred to Phase 3.2). M-B.5c future work: relocate_initrd branch
     DONE (M-B.7a/b/c — C-oracle DIFF-PASS + remove() defect fixed);
     brk/setup_data/bios/snb reservations DONE (M-B.8 — probe-verified
     + implemented; C-oracle addendum DONE — 20 scenarios DIFF-PASS);
     zone-unavailable/Initmem emission with the zone unit.
  2. Image milestone (M-B.6) **DONE**: design note (M-B.6a) + pipeline
     (M-B.6b) + formal verification (M-B.6c — DIFF-PASS ×5 boots
     compressed; addendum: formal uncompressed regression capture
     DIFF-PASS ×2 legs). No open M-B.6 evidence gaps.
  3. Boot/memory slice: M-B.1..M-B.6 complete; M-B.7 (initrd relocate
     branch) DONE — M-B.7a (design §3.6 + memblock allocation
     primitives + tests), M-B.7b (payload integration + boot
     regression gates: easy-path DIFF-PASS x2), M-B.7c (C-oracle leg =
     the hard-path differential evidence: 18 scenarios DIFF-PASS;
     caught + fixed the RegionList::remove clobber defect); M-B.8
     (the four setup.c reservation flows — probe-verified QEMU facts +
     implemented; reg/flag DIFF-PASS; C-oracle addendum DONE — 20
     scenarios DIFF-PASS). Zone/memmap unit (M-B.9) DONE: design §3.8
     (M-B.9a), payload + boot matrix ×4 configs (M-B.9b), C-oracle
     differential 10 scenarios DIFF-PASS (M-B.9c) — **Phase 3.1
     complete**. Remaining in the slice: M-B.5d IDT bridge + D8
     zonelists cluster, both Phase 3.2. Units beyond these
     (console/earlycon, ACPI, …) are NOT yet designed — derive from
     baseline analysis per the mission rule before starting.
  4. Phase 1 remainder (later, when needed): cross-arch build feasibility
     probe (LLVM), baseline kselftest/KUnit capture into the harness.

## Mission scope honesty note

The Linux kernel baseline is ~40M+ lines of C across ~30 architectures and thousands of
drivers/subsystems. Full behavioral replacement is a multi-year engineering program; this
ledger tracks real, verified increments only. Nothing counts as complete unless it has the
evidence class recorded below. **No completion claim will be made until the acceptance
criteria in AGENTS.md are fully satisfied.**

## Evidence classes

Every work-unit entry below must carry one or more of:

- `impl` — Rust implementation landed (paths + commit)
- `build` — reproducible build recorded (toolchain, config, command, log path)
- `test` — unit/integration test executed (command + result log path)
- `diff-pass` — differential check vs baseline passed under equivalent conditions
- `unverified` — implemented/compiled but not yet differentially verified (never count as done)
- `inventory` — source-derived coverage data (generator + output paths)

## Status classification — 2026-12-18 reclassification correction

Per the permanent AGENTS.md Execution-discipline amendment (2026-12-18):
functional subsystem behavior and its observable output are implemented
**together**; announcement-only models never substitute for subsystem
initialization/operation; work order follows real source dependencies,
not golden-log order. Four explicit classes — FUNCTIONAL, PARTIAL
MODEL, ANNOUNCE MODEL, INTEGRATED — are defined, and every component
mapped, in `docs/inventory/07-implementation-classification.md`
(referenced from `status-map.json` / `00-overview.md`).

**Reclassification of the ledger (correction, not a scope change — all
recorded DIFF-PASS/test facts stand unchanged):**

1. Genuinely FUNCTIONAL (oracle/probe-verified real implementations;
   boot/integration status as recorded): boot protocol/head/early
   print (M-B.1..3), compressed boot + DEFLATE (M-B.4/6), e820
   (M-B.5a), sanitize (M-B.5b), memblock incl. allocation primitives
   (M-B.5c/7), setup reservation flows (M-B.8), buddy boot-free +
   runtime-free paths (M-B.11/12); FUNCTIONAL-but-not-yet-consumed
   libraries: SLUB (M-B.13), xarray (M-B.21), vmap_area (M-B.22).
2. PARTIAL MODELS: zone/memmap + zonelist windows (M-B.9/10),
   vmalloc-stat windows (M-B.16/19/20) — real derived math over live
   payload state, no live subsystem behind them.
3. ANNOUNCE MODELS: the boot-log window units M-B.14..M-B.35
   (vfs-caches, start_kernel, console/srcu/pid/vfs announces,
   cmdline+logbuf, percpu, ACPI/HPET/APIC, TLB, smpboot, mitigations/
   FPU, smpbringup, post-Memory initcalls, device-probe window).
   M-B.36-F (2026-12-18) re-earns its DIFF-PASS from a FUNCTIONAL
   parse path (rust/acpi-parse over live firmware tables) and is
   classified PARTIAL MODEL, not announce: the remaining shadowing
   is the AML interpreter + pci_host_bridge lifecycle, not the
   value derivation.
   Their byte-exact DIFF-PASS results verify the OUTPUT DERIVATION
   from live firmware/hardware inputs, and several embed FUNCTIONAL
   probe sub-parts (cpuid, XGETBV, MADT walk, SMBIOS scan, MCFG/ECAM,
   conf1 probe) — but the shadowed subsystems (IDT, CPU init, SMP
   bringup, timers, RTC, audit, MTRR, kprobes, hugetlb, PCI device
   model) are NOT implemented, so NO window unit counts as subsystem
   completion in the inventory. Where a window unit was described as
   "LANDED", that means "byte-exact output window landed", not
   "subsystem done"; the binding integration obligations are listed
   per-unit in the classification doc.
4. From 2026-12-18 forward every new unit is FUNCTIONAL-FIRST: the
   line(s) it emits are produced by the subsystem actually running;
   existing ANNOUNCE windows remain as compatibility harnesses and are
   DELETED (derivation replaced by the functional producer) exactly
   when their subsystem lands, with the byte-exact DIFF-PASS re-earned
   from the functional path in the same unit. M-B.36 (renumbered
   **M-B.36-F**) LANDED 2026-12-18 as the functional ACPI-table/
   AML-namespace/resource parse unit (L176/L178-L184/L188-L195
   derived ONLY from a live parse of the real DSDT/FADT/MADT — no
   formulas or constants; the four `_OSC`-family lines L177/
   L185-L187/L196 stay deferred pending the AML interpreter), and
   M-B.37-F follows as the functional PCI host-bridge + bus-0
   enumeration unit (real ECAM/config reads producing the device
   lines).

## Work log (chronological)

### 2026-12-17 — Session start / bootstrap

- Inspected environment: empty workspace (only `AGENTS.md`), no git repo, no `PROGRESS.md`.
  Toolchain present: rustc/cargo 1.99.1, gcc, clang, make, cmake, qemu-system-x86_64 11.1.4,
  git 2.56.1; 24 cores, 62 GiB RAM, 3.7 TiB free disk. Network OK to kernel.org/github.
  `qemu-system-aarch64` and `nasm` NOT installed (recorded; affects later verification matrix).
- Upstream discovery: kernel.org `releases.json` → mainline 7.4-rc7 (2026-12-13),
  latest stable **7.3.9** (2026-12-14), longterms 6.18.68 / 6.12.122 / 6.6.165 / 6.1.195.
  Host runs 7.3.8-arch1-1.
- **Baseline decision**: pin stable v7.3.9 (tagged, immutable, official tarball + published
  checksums; current production kernel line matching the host). Rationale recorded in
  `docs/provenance.md`. Not silently changed thereafter.
- `git init -b main`; initial commit `2f8cf7a` (AGENTS.md only).
- Started background jobs: official tarball + `.sign` + `sha256sums.asc` download;
  shallow clone of stable tree @ v7.3.9 into `/home/jeremy/ferrinux-ref/linux`.
- Created `PROGRESS.md` (this file), `docs/provenance.md` (skeleton).
- **Provenance verified** (`docs/provenance.md`):
  - tarball SHA256 `0b4e36af…dcc34ae` == kernel.org published `sha256sums.asc` ✔
  - PGP: Good signature, Greg KH stable-release key `647F…693E` (via kernel.org
    WKD, isolated keyring; fingerprint cross-checked vs kernel.org signature page) ✔
  - git-clone ↔ tarball content cross-check: pending clone completion.
- Wrote `tools/inventory/gen_inventory.py` + `run.sh` (deterministic baseline
  inventory generator) and `tools/README.md`.
- **Clone completed** (96,108 tracked files); HEAD = `d88db0afbbce` = pinned commit;
  `git describe` = v7.3.9; status clean.
- **Cross-check completed**: extracted official tarball vs clone → `diff -rq`
  identical over all files (exit 0). Provenance chain now complete:
  sha256 ✔ + PGP ✔ + git↔tarball ✔. Extracted copy removed; `.tar.xz` retained.
- **Reference tree frozen read-only** (`chmod -R a-w`); git read ops verified post-freeze.
- Verified init-fixture constants against pinned baseline source (caught a real
  error: `LINUX_REBOOT_CMD_POWER_OFF` is `0x4321FEDC` in v7.3.9, not the commonly
  misremembered value; syscall numbers write=1/uname=63/reboot=169/iopl=172
  confirmed vs `arch/x86/entry/syscalls/syscall_64.tbl`).
- `tests/initramfs/init.rs`: dependency-free static fixture (x86_64-unknown-none,
  panic=abort, non-PIE ET_EXEC, 3.3 KB) — builds clean; QEMU-only execution policy
  (never run on host: it requests poweroff).
- QEMU harness `tools/qemu/run_kernel.sh` + initramfs builder committed;
  initramfs image built (sha256 `3fa15baa…9519`).
- Rust targets installed via rustup: `x86_64-unknown-linux-musl`,
  `x86_64-unknown-none` (host target gnu pre-existing).
- **Inventory generated** (`docs/inventory/`): 96,096 files + 12 symlinks
  (generator fixed to count symlinks exactly; regeneration running),
  43,923,937 physical lines, 21 architectures, 21,560 Kconfig symbols,
  1,297 asm files, 960 uapi headers, 496 baseline Rust files (rust/ =
  Rust-for-Linux infra already in baseline — must be covered too).
- **Reference build started** (x86_64 defconfig, out-of-tree `O=`, background).

### 2026-12-17 — Phase 1 completion + Phase 2 design

- **Reference build**: x86_64 defconfig BUILD-OK, 86s (-j24), gcc 16.2.1;
  bzImage sha256 `eed554fa…e78d`, vmlinux `991db68a…1ff13`; recorded in
  `docs/reference-builds.md` (+ `tools/reference/build_reference.sh`).
- **Golden capture**: `tests/golden/reference-defconfig-boot.log{,.meta}` —
  baseline boots (q35/qemu64/2048M/4smp), runs init fixture, RAN-TO-END.
  Harness bugs found+fixed en route: `-initrd` option name; isa-debug-exit
  exit formula empirically verified `(v<<1)|1` (two probe values 0x31→99,
  0x02→5); UART drain added to fixture (truncated final line fixed).
- **Inventory fixes**: symlink-exact counts (96,006+102 = 96,108 = git
  ls-files); KUnit census corrected to KUNIT_CASE family incl. wrappers
  (4,215). Regenerated.
- **Deep baseline analysis for boot slice** (all verified against source):
  bzImage composition (pad4k(setup.bin)||payload), setup.ld layout +
  ASSERTs + built-symbol values, header field offsets, zeropage layout,
  QEMU `x86_load_linux()` (fetched from QEMU master), real-mode entry
  contract, pm.c/pmjump.S PM handoff, payload startup_32 ABI ("entry is 0,
  ABI immutable", %esi=zeropage, BP_scratch temp stack), 32/64-bit boot
  protocols, setup_sig integrity check.
- **Design refined**: `docs/design/x86-boot-slice.md` (full evidence +
  component architecture + milestone breakdown M-B.1..M-B.5 + recorded
  decisions: real-mode stubs as inventoried exceptions E-001 in
  `docs/exceptions.md`; version-string policy; tracked first-slice
  deviations: uncompressed payload, non-relocatable, BIOS/QEMU path only).
- **Next**: implement M-B.1 (rust/ workspace: boot-x86_64 setup block,
  kernel-x86-64 payload crate, xtask image assembler/verifier) and verify
  first load+boot under the fixed harness.

### 2026-12-17 — M-B.1: rust/ workspace + x86_64 boot slice — FIRST BOOT

Evidence classes: impl + build + test (verdict RAN-TO-END); preliminary
differential observations recorded (full M-B.2 comparison pending).

- **rust/ workspace landed**: `xtask` (build orchestration: setup block via
  gcc -m16 + ld + objcopy mirroring the baseline kbuild pattern; payload via
  cargo x86_64-unknown-none; image assembly pad4k(setup)||payload;
  header-field verification; ABI layout checks entry32@0x100000 /
  entry64@0x100200 / .entry32 size ≤ 0x200; build records), `boot-x86_64/`
  (setup.S + setup.ld — exception E-001), `kernel-x86-64/` (payload crate:
  global_asm boot stubs + Rust serial console + zeropage observation),
  `rust/README.md`.
- **Image**: `rust/dist/ferrinux-mb1-x86_64.bin` sha256
  `b9af9fef67b23eff382c4df54ff9954a9490827d0d2ac5377b069f6f1963a38f`
  (record `rust/dist/build-record-mb1.json`); setup.bin 1914 B (8 sectors),
  payload.bin 7072 B; header verified: protocol 0x020f, cmdline_size 2047,
  xloadflags 0x0001, relocatable 0, pref_address 0x100000.
- **Boot result**: RAN-TO-END under fixed conditions (q35/qemu64/2048M/
  4smp, -initrd, append `console=ttyS0 panic=-1 quiet`). Capture:
  `tests/golden/ferrinux-mb1-boot.log` + `.meta`. Guest-verified facts:
  zeropage=0x10780; protocol=0x020f, type_of_loader=0xb0, loadflags=0x81
  (QEMU patches observed through the zeropage copy); cmdline echoed;
  ramdisk=0x7ffcf000 size=1697 (matches the x86_load_linux initrd
  placement analysis); alt_mem_k=64320; kbd_status=0x00; 9 e820 entries.
  **Preliminary differential**: e820 entries [0..3] match the baseline
  golden semantics (RAM 0x0-0x9fc00; EBDA reserved; BIOS reserved; RAM
  0x100000-0x7ffdefff — our 0x100000+0x7fedf000 lands on the same end
  address).
- **Boot debug chain** (all root-caused; raw evidence:
  `docs/evidence/mb1-boot-debug-20261217/`, `tests/asm-syntax/`):
  1. rustc `global_asm!` defaults to Intel parsing; bare symbols become
     MEMORY operands → every address immediate silently corrupted →
     triple fault at the PM far jump. Fix: leading `.att_syntax`
     directive (byte encodings probe-verified; tests/asm-syntax/).
  2. Intel-mode mnemonic findings: `lret`/`lretl` invalid (`retf` valid);
     `.` invalid as a branch operand — both moot under `.att_syntax`.
  3. setup.S GDTR base never relocated (stored to a dead bss symbol) →
     GDT base 0 → #GP at the PM far jump → triple fault. Fix: patch
     `gdt_ptr+2` (mirrors baseline pm.c:83-88). QEMU `-d int,cpu_reset`
     traces pinpointed both faults (register dumps in evidence).
  4. `in eax, dx` (32-bit port read) → QEMU serial.c `size==1`
     assertion → SIGABRT. Fix: byte access (`in al, dx`).
  5. Implicit register clobbers in `asm!` templates (undeclared dx/al/ax
     used inside templates) → LLVM allocator corruption: serial writes
     landed on the LSR port (0x3fd instead of THR 0x3f8), loop index
     runaway. Diagnosed via QEMU monitor `info registers` + disassembly
     of the stall. Fix: fixture-proven named-register style
     (`in("dx")`/`out("al")`). Rule recorded in
     `tests/asm-syntax/README.md` "Probe 4".
  6. Harness: `run_kernel.sh --marker` option (kernel-level completion
     markers; default remains the initramfs fixture's).
- **Baseline re-verification against the frozen tree (parity fixes)**:
  CR0_STATE = 0x80050033 (the earlier design-phase value 0x80030033 was
  WRONG — re-derived from processor-flags.h:179-181 + bit defines
  :51-72); CMDLINE_SIZE = 2048 → header field 2047 (arch/x86/include/
  asm/setup.h:7 + header.S:384 — NOT the uapi generic 512); PD flags
  0x183 (head_64.S:228), PML4/PDPT 0x1007 (:211/:217), TSS sel 0x20,
  GDT descriptor bytes (:499-508), startup_32/64 sequences (:82-278,
  :282-338) re-verified line-by-line.
- **Ledger fix**: the golden meta file is `reference-defconfig-boot.meta`
  (the brace notation `log{,.meta}` earlier implied a `.log.meta` name).

### 2026-12-17 — M-B.2: zeropage consumption depth + FIRST DIFF-PASS

Evidence classes: impl + build + test + **diff-pass** (first differential
pass of the mission; scope = command-line echo + e820 map recognition only).

- **Payload zeropage consumption (baseline semantics, cited per item)**:
  cmdline ptr = hdr.cmd_line_ptr | ext_cmd_line_ptr<<32 (head64.c:185-192),
  copy bounded by COMMAND_LINE_SIZE=2048 (head64.c:209-210), echo NUL-
  terminated like setup.c:909's %s; ramdisk hdr|ext OR (setup.c:297-315);
  sentinel check at zp+0x1ef with fail-loud halt (sanitize trigger per
  bootparam_utils.h:35-90; full rebuild tracked to M-B.5 — needs a 4 KiB
  scratch); documented that the baseline kernel performs no hdr
  magic/version validation (loader contract, Documentation/arch/x86/boot.rst).
  Offsets re-verified against the frozen tree (bootparam.h:117-163:
  ext_ramdisk 0x0c0/0x0c4, ext_cmd_line_ptr 0x0c8, sentinel 0x1ef, hdr
  0x1f1, cmdline_size 0x238, e820_entries 0x1e8, e820_table 0x2d0).
- **Two defects found by differential analysis and fixed**:
  1. setup.S collected e820 with int-15h descriptor width 24 and a 24-byte
     copy stride — self-consistent with our own reader but violating the
     20-byte packed uapi ABI a kernel consumes (bootparam.h:159 table
     region 0x2d0..0xcd0 = 128×20; e820.c BUILD_BUG_ON(sizeof != 20);
     baseline memory.c:22 `ireg.cx = sizeof(buf)`, :28 `*desc++ = buf`).
     A baseline kernel consuming the M-B.1 zeropage would have read
     garbage from entry 1 on. Fixed to width/stride 20 (setup.S).
  2. The payload printed e820 sizes with an 8-digit hex mask — the top
     entry's 0x300000000 size printed as 0x00000000 (visible in the M-B.1
     capture). Fixed to full 64-bit width (main.rs). The zeropage data
     itself was always correct; defect 1 was the real ABI bug.
  Both were invisible to single-side testing (writer+reader sharing the
  same wrong stride "matched") — exactly the failure class the
  differential contract exists to catch.
- **Tooling**: `tools/tests/compare_boot.py` — conditions equivalence from
  the .meta files (qemu/machine/cpu/mem/smp/initramfs/append), command-line
  echo, e820 entry count/start/end/type, gap sequences derived with
  e820__print_table semantics (range_end_prev starts at 0; gap when
  start > range_end_prev), baseline type-name normalization (e820.c:190-203
  + types.h:10-38). `--self-test`: parser round-trip against the real
  golden block + three defect injections (truncated 64-bit size, wrong
  type, cmdline mismatch) — all caught. DIFF-PASS/DIFF-FAIL exit codes
  for automation.
- **Diff run**: replacement re-run under the golden's EXACT conditions
  (append `console=ttyS0 panic=-1`, no `quiet` — the golden predates the
  harness default that adds quiet); capture
  `tests/golden/ferrinux-mb2-boot.log{,.meta}`; image sha256
  `0b386bf8c4ed8a681f4731c398c5e8a8f6dacf34625f49f0bba21842838ac98f`
  (record `rust/dist/build-record-mb2.json`; xtask gained --record/
  --milestone so milestone records stay frozen; default record file
  `build-record.json`). Verdict **DIFF-PASS**: conditions 7/7, cmdline
  identical, 9/9 entries (start/end/type), 5/5 gap ranges identical.
  Report + evidence narrative: `docs/evidence/mb2-diff-20261217/`.
- **Docs/harness**: tests/README.md (verdict-mapping fix: isa-debug-exit
  value 0x31 → QEMU exit 99, previously misdocumented as 98; tooling
  section), rust/README.md (record naming, MB2 marker, diff usage),
  tests/golden/README.md index (mb2 capture + M-B.1 superseded note),
  design doc M-B.2 → ACHIEVED, exceptions.md E-001 M-B.2 note,
  status-map.json arch evidence/notes.
- **Not claimed**: full boot-output parity (M-B.3); the e820
  sanitize/merge pipeline (M-B.5 — identity for this capture: golden mem/
  gap lines map 1:1 to the raw entries); other machine configurations
  (unverified discipline).

### 2026-12-17 — M-B.3: early output protocol parity — STRICT DIFF-PASS

Evidence classes: impl + build + test + **diff-pass** (strict: byte-exact
line-protocol comparison; scope = the slice's implemented observable
surface: banner / Command line / RAM-map header / BIOS-e820 table).

- **Protocol implemented in the payload** (baseline sources cited inline
  in main.rs): start_kernel order (init/main.c:1021 banner → setup.c:909
  Command line → setup.c:975/e820.c RAM map); `[%5lu.%06lu] ` time prefix
  (printk.c:1355-1360 + info_print_prefix:1376-1394; ts 0.000000 — every
  golden compared line is 0.000000); 8250 console CR-before-LF write
  semantics (8250_port.c __serial8250_console_fifo_write, mirrored
  state-machine-exact incl. the non-advance on the CR-insert branch);
  e820__print_table rendering (gap synthesis, range_end_prev from 0,
  `%#018Lx` ranges, e820_print_type names, FW_BUG out-of-order case);
  banner format init/version-timestamp.c:24-26.
- **Identity/build-metadata decisions recorded** (design doc section
  "Identity / build-metadata decisions"): version identity 7.3.9 exact;
  metadata fields TRUE (by@host, rustc+gcc+ld identification, LC_ALL=C
  date timestamp in baseline style); migration-state UTS_VERSION
  `#1 <timestamp>` (no SMP/PREEMPT claims until those subsystems land);
  xtask injects via generated src/build_info_gen.rs (gitignored,
  dep-info-tracked include!; build.rs rejected — RUSTFLAGS -T would
  corrupt the build script's link). Comparison policy: version identity
  exact, metadata pattern-checked.
- **M-B.1/M-B.2 raw diagnostics retired** from the normal path (evidence
  lives in their captures); sentinel fail-loud + completion marker kept
  (harness artifact, documented deviation).
- **Three defects found and fixed inside this unit** (all caught by the
  differential discipline, none by single-side testing):
  1. Payload ConsoleOut consumed `\n` on the CR-insert branch (baseline
     does not advance; the LF emits next iteration) → records terminated
     CR-only → the whole protocol block collapsed onto one log line
     (raw: qemu-logs ferrinux-mb3-func/-diff runs). Fixed
     state-machine-exact.
  2. Tool masking chain: checks [3]-[5] search-based regexes matched
     mid-line content while [6] SKIPped ("legacy capture") → FAIL
     downgraded to SKIP. Fixed: [6] masking guard (protocol-mode text
     content + zero line-start records = FAIL) + self-test defect 7.
     Lesson: a fallback that can silently downgrade FAIL to SKIP is a
     correctness hazard in the verification tool itself.
  3. Tool firmware-join asymmetry: firmware's last message joins the
     first kernel record on one line in BOTH captures; golden side
     tolerated via prefix search, replacement side required line-start
     match → false "banner count 0/1". Fixed with first-record-only
     tolerance.
- **Escape-burst attribution resolved** (docs/evidence/
  mb3-console-protocol-20261217/): the terminal-escape bursts in
  -nographic captures are host-side stdio-chardev artifacts, NOT guest
  output — proven by a `-serial file:` baseline capture (zero ESC bytes;
  a guest-emitted burst would be the capture's first bytes). Also proven:
  guest serial protocol is capture-configuration-independent (golden
  kernel section vs -serial file: capture share their first 1782 bytes
  byte-identically; divergence only at per-run nondeterministic TSC/timestamp
  fields — permitted-outcome comparison per PLAN). strace unavailable on
  host (noted); attribution rests on the capture-position argument.
- **Diff run**: golden's exact conditions (append `console=ttyS0
  panic=-1`); capture `tests/golden/ferrinux-mb3-boot.log{,.meta}`; image
  sha256 `dd4140367096388994294b989c01b39ff13550119b5907b39048aa25008a0789`
  (record `rust/dist/build-record-mb3.json`). Verdict **DIFF-PASS**:
  conditions 7/7, cmdline identical, 9/9 entries, 5/5 gaps, [6] strict:
  CRLF + early prefix + banner identity + byte-exact Command line /
  header / all 14 e820 protocol lines + record order. Report + narrative:
  `docs/evidence/mb3-diff-20261217/`. Self-test: 9 checks ALL OK
  (raw + protocol modes, 7 defect injections).
- **Docs**: design doc M-B.3 ACHIEVED + identity-decisions section;
  golden README index (mb3 capture); rust/README (MB3 marker, protocol
  scope, generated-source note); exceptions register unchanged (E-001
  scope note stands; no new non-Rust components).
- **Not claimed**: messages after the RAM-map block (NX/APIC/DMI/tsc/...);
  console-registration timing structure (baseline replays a printk buffer
  to the registered console; payload writes directly — observably
  equivalent for this slice's lines); baud-rate observability (chardev
  capture is baud-insensitive); other machine configurations.

### 2026-12-17 — M-B.4: compression decision + in-tree Rust decompressor

Evidence classes: impl + build + test (host-side verification; boot
integration deferred — deviation explicit, tracked).

- **Decision** (design doc M-B.4 entry): in-tree pure-Rust decompressor;
  vendored-crate option rejected (baseline precedent = in-tree vendoring
  lib/zlib_inflate + lib/decompress_inflate.c; AGENTS.md dependency
  minimization; supply-chain/review burden on a production kernel);
  uncompressed stays the current-state protocol-valid deviation with an
  explicit trigger — boot integration lands with the image milestone
  after M-B.5 (the decompression destination needs memory-map awareness;
  current slices are small; loaders accept uncompressed, proven).
- **Crate `rust/decompress-gz`** (no_std, `#![forbid(unsafe_code)]`):
  RFC 1951 inflate (stored/fixed/dynamic; canonical Huffman,
  bit-at-a-time clarity-first design; zero allocation) + RFC 1952
  container + CRC32 utility (compile-time table). Baseline semantics
  mirrored from lib/decompress_inflate.c: header check (>= 10 bytes,
  magic 1f 8b 08), fixed 10-byte skip + optional FNAME with exhaustion →
  "header error", RAW DEFLATE (-MAX_WBITS, 32 KiB window), trailer
  NEVER enforced (baseline ignores it), Z_STREAM_END == success, error
  classes mapped to baseline strings (`baseline_string()`). Recorded
  superset divergence: full RFC 1952 header parse (FEXTRA/FCOMMENT/HCRC)
  vs the baseline's FNAME-only skip (quirk; byte-identical for FLG=0
  streams — the reference bzImage's single gzip stream is FLG=0,
  verified). License: original code GPL-2.0-only; no zlib source copied
  (specification-derived implementation).
- **Ground-truth discovery (zlib cross-check)**: the compression INPUT
  is `vmlinux.bin.all` = vmlinux.bin (44,740,128) ++ vmlinux.relocs
  (840,000) = 45,580,128 bytes (arch/x86/boot/compressed/Makefile:132-136,
  CONFIG_X86_NEED_RELOCS=y). The differential test's initial expectation
  (bin alone) was wrong — zlib said 45,580,128 and my DstExhausted fired
  exactly at the true boundary (independent corroboration). Boot
  integration must decompress bin+relocs AND apply the relocs (recorded
  for that milestone).
- **Verification**: 13 fixtures (host-generated 2026-12-17, every stream
  zlib-cross-verified at generation time; stored/dynamic/fixed raw +
  FNAME/FEXTRA/FCOMMENT/HCRC + truncation/corruption); `cargo test -p
  decompress-gz`: **15/15 pass** (1.90s); baseline payload differential:
  15,466,812 gzip bytes → 45,580,128 bytes out, byte-exact vs
  bin++relocs, trailer CRC32+ISIZE verified, 1.56s; no_std bare-target
  build OK (`--target x86_64-unknown-none`). Evidence:
  `docs/evidence/mb4-decompress-20261217/` (test-output.log + README).
  Gated differential prints explicit SKIP (never silent pass) without
  the reference tree.
- **Toolchain note**: cargo forbids `panic` in package-specific profiles
  — the test-harness unwinding requirement is documented via
  `CARGO_PROFILE_RELEASE_PANIC=unwind` env override (workspace comment);
  default dev-profile tests are unaffected.
- **Spelling incident (transparency)**: a byte-level audit
  (chr()-constructed probes, hex dumps) during the workspace edit found
  the crate directory/package name is `kernel-x86-64` (hyphen) while
  three docs/comments carried `kernel-x86_64` (underscore) references —
  fixed to the real spelling. No functional impact (builds always used
  real paths; the cargo members line was already correct). Lesson
  recorded: verify path spellings at byte level when mismatches are
  suspected; the earlier "invisible mismatch" edit failures in this repo
  are the same root class (typed spelling vs on-disk spelling).
- **Not claimed**: boot-time decompression behavior (deferred, above);
  compression-side image tooling (xtask host gzip at the image
  milestone); performance measurements (bit-at-a-time design is
  clarity-first; 45.5 MB in 1.56s debug — adequate for the boot slice,
  optimization path recorded in the crate).

### 2026-12-17 — M-B.5 design note: x86 memory slice (Phase 3.1)

Evidence classes: design artifact (no impl/build/test claimed).

- `docs/design/x86-memory-slice.md` written per the PLAN slice rule
  (design note citing baseline source paths first). All baseline facts
  line-verified against the frozen tree during analysis:
  - sanitize_boot_params semantics (bootparam_utils.h:38-96): sentinel
    gate → full 4096-byte zero + 20-field preserve list; preserve list
    offsets/sizes tabulated (bootparam.h:117-163; edd_info=36,
    edd_mbr_sig_buffer=64, hdr=123, e820_table=2560 — arithmetic checked:
    total struct = 0x1000). Non-preserved fields zeroed when sentinel
    fires (kbd_status, acpi_rsdp_addr, ext_ramdisk_*, ext_cmd_line_ptr) —
    recorded as behavior to mirror faithfully. Idempotence proven (sentinel
    not preserved).
  - e820 pipeline: e820__memory_setup prints the SANITIZED table
    (e820.c:1272-1286) — the M-B.3 raw-print DIFF-PASS held because QEMU's
    map is already sanitized; append_e820_table error classes
    (-ENOENT/-EINVAL, :449-473); __e820__range_add append-only +
    table-full pr_err (:165-183); kernel table size E820_MAX_ENTRIES =
    128 + 3*MAX_NUMNODES = 320 under defconfig (types.h:80,
    CONFIG_NODES_SHIFT=6); e820__update_table full algorithm (:344-446):
    nr<2 → -1 untouched, overflow bail, change points, cpcompare order
    (:309-325, end-marker > start-marker at equal addr), overlap
    max-type resolution, e820_type_mergeable (PRAM/SOFT_RESERVED
    no-merge, :329-342), bounds-break truncation; type enum values
    (types.h:10-38: RAM=1 ... PRAM=12, SOFT_RESERVED=0xefffffff).
  - memblock ingestion (e820.c:1288-1348) + reservation sequence
    (setup.c: early_reserve_initrd :349-361, reserve_initrd :363-390 incl.
    "RAMDISK:" print + PAGE_ALIGN end, reserve_brk :283-292).
  - "Memory:" line inputs (mm_init.c:2550-2598, K() = mm/internal.h:747,
    get_num_physpages mm.h:4179-4187); equivalence caveat recorded:
    section-size figures are image-specific — verifiable invariants are
    format, K(physpages) total (golden 2096628K under -m 2048), and
    reserved-figure consistency.
- Sub-unit decomposition: M-B.5a e820 processing crate (dual-oracle
  differential: frozen-baseline C oracle harness + golden-line QEMU map
  diff; payload integration gated by M-B.3 DIFF-PASS regression), M-B.5b
  sanitize rebuild (C oracle = real bootparam_utils.h; boot-path sentinel
  differential recorded unverified — custom loader needed), M-B.5c
  reservation model + opt-in Memory:/RAMDISK: emission (cmdline flag so
  fixed-condition captures stay protocol-clean; NUMA single-node
  reduction recorded), M-B.5d IDT bridge (decision: deferred to Phase 3.2
  — no interrupt consumer in the memory slice; baseline facts pinned).
- Boot-slice doc M-B.5 entry updated to point at the design note.

### 2026-12-17 — M-B.5a: e820 processing crate + payload integration

Evidence classes: impl + build + test + diff-pass (host oracle leg) +
diff-pass (boot leg, three memory configs).

- **Crate `rust/e820`** (no_std, `#![forbid(unsafe_code)]`): mirror of
  the arch/x86/kernel/e820.c early-boot subset — `range_add`/
  `append_e820_table` (:165-188, :449-473; -ENOENT/-EINVAL classes;
  table-full pr_err text + format), `update_table` (:344-446: change
  points, cpcompare end>start ordering, overlap max-type resolution,
  PRAM/SOFT_RESERVED no-merge, bounds-break truncation), fallback map +
  who selection (:1244-1259), `memory_setup_default` composition
  (:1234-1265). Packed 20-byte E820Entry (M-B.2 ABI lesson; const
  asserts). Baseline `__initdata` statics mirrored as caller-provided
  scratch (UpdateScratch), keeping the crate unsafe-free.
- **C-oracle differential** (`tools/oracle/e820/`): anchor + brace-
  balanced extraction of 8 fragments from the FROZEN tree (provenance
  json: line ranges + sha256 per fragment), real lib/sort.c, stub
  headers; SHARED 37-scenario corpus; canonical dumps byte-compared.
  **DIFF-PASS: 842 lines identical.** Coverage: QEMU real map (identity
  sanitize), overlaps (all pairs/three-way/full-coverage), adjacent
  merges + no-merge types, zero-size, overflow (EINVAL partial / skip),
  same-address ties (validates the stable-sort tie-order invariance
  argument against the REAL sort), truncation staircase (320 entries),
  table-full message widths, fallback combinations, nr overrides.
- **Finding (caught by the differential)**: glibc-vs-kernel printf
  divergence on `%#x` value zero — the KERNEL (lib/vsprintf.c number()
  :466/:490-495/:535-543) emits the `0x` prefix unconditionally for
  base 16; glibc omits it. Kernel is the authority: the Rust formatter
  mirrors it (pinned by literal test, hand-computed from vsprintf.c);
  the scenario corpus avoids the zero edge (documented, not normalized
  away). All non-zero values agreed byte-identically.
- **Payload integration**: zeropage parse (20B stride, count cap) ->
  `memory_setup_default` (append/fallback/update; alt_mem_k +
  screen_info.ext_mem_k fallback inputs) -> RAM-map header + sanitized
  table printed with the baseline's `who` label prefix (e820.c:205-232
  `"%s: [mem/gap ...]"`). bss statics (MB5A_*; single-threaded
  interrupts-disabled invariant documented). Tracked deviation #2
  (raw e820 print) RESOLVED.
- **Verification**: 7/7 host tests; no_std bare-target build; image
  `e6557b3be846c31c5b2c9ff70d99477afe75ed60563d13c73b40d15e5c74d641`
  (record build-record-mb5a.json); boot RAN-TO-END + strict compare
  **DIFF-PASS at -m 2048** (M-B.3 protocol parity maintained: 14 lines
  byte-exact — sanitized == raw on QEMU's clean map, as predicted) and
  **DIFF-PASS at -m 512 / -m 4096** (fresh baseline variation goldens
  captured under identical conditions; -m 4096 covers >4G entries:
  15 lines byte-exact). Evidence:
  `docs/evidence/mb5a-e820-20261217/`; oracle README
  `tools/oracle/e820/README.md`.
- **Not claimed**: sanitize_boot_params (M-B.5b next); reservations/
  Memory: accounting (M-B.5c); NUMA multi-node (single-node q35 only,
  recorded); boot-path dirty-map differential (QEMU maps are clean —
  the dirty-map behavior is covered by the oracle leg, not by a boot
  run; a broken-map boot test would need a custom loader, recorded).

### 2026-12-17 — M-B.5b: sanitize_boot_params rebuild (deviation #1 resolved)

Evidence classes: impl + build + test + diff-pass (host oracle leg) +
diff-pass (boot leg).

- **Crate `rust/bootparam`** (no_std, `#![forbid(unsafe_code)]`):
  mirror of `sanitize_boot_params` (arch/x86/include/asm/
  bootparam_utils.h:38-96) — sentinel gate (0x1ef), 20-field preserve
  list (offsets/sizes per bootparam.h:117-163 + struct definitions),
  full-rebuild semantics. In-place equivalent chosen: "zero every
  non-preserved byte" == the C scratch rebuild (ranges disjoint —
  const-bounds + runtime disjointness audit); idempotence proven
  (sentinel not preserved; baseline calls sanitize 3x — head64.c:206,
  misc.c:422, pgtable_64.c:110). Recorded consequences mirrored, not
  "fixed": kbd_status/acpi_rsdp_addr/ext_ramdisk_*/ext_cmd_line_ptr
  zero when the sentinel fires.
- **C-oracle differential** (`tools/oracle/bootparam/`): the REAL
  frozen `bootparam_utils.h` + `bootparam.h` (uapi) compiled host-side
  against stub linux/{types,ioctl,array_size}.h (the real header's
  "do not add completing #includes" note mirrored: environment
  provided by the includer); REAL `struct boot_params`;
  `_Static_assert`-pinned sizeof==0x1000 + sentinel offset==0x1ef;
  SHARED 6-scenario corpus; full 4096-byte results byte-compared.
  **DIFF-PASS: 12 dump lines identical.**
- **Finding caught by the oracle (fixed + recorded)**: first run
  diverged at exactly 0xdd8 (= 0xd00+216) — the Rust preserve list
  carried `edd buffer = (0xd00, 216)` from a CIRCULAR arithmetic check
  (492-276=216; eddbuf and `_pad9` are ADJACENT, not overlapping).
  Truth: `sizeof(struct edd_info) = 82` (8 + edd_device_params 74;
  edd.h:173-181) -> eddbuf = 6x82 = **492**, ending 0xeec. All 19
  other fields matched byte-exactly in the first run. Fixed +
  design-note §3.1 row 19 corrected WITH the wrong-derivation record
  (transparency: the design entry's "arithmetic verified" claim was
  wrong — recorded here, not silently rewritten). Lesson: hand-derived
  struct sizes must be oracle-verified; a "check" that validates the
  wrong decomposition proves nothing.
- **Payload integration**: fail-loud sentinel check (M-B.2) REPLACED by
  the real rebuild at the same position (early, before protocol
  output — mirroring head64.c:206 before setup_arch). QEMU's loader is
  spec-compliant (sentinel == 0; setup.S constructs the zeropage per
  the boot-spec contract) -> sanitize is a no-op; regression gate:
  boot RAN-TO-END + strict compare **DIFF-PASS** (14 protocol lines
  byte-exact), image sha256 66ae10f2105b00f869bd3e219b2fe1d9d5f8efb40
  26c99bb67949d8fdb329722 (record build-record-mb5b.json). put_hex/
  ZP_SENTINEL retired (crate owns 0x1ef now). Tracked deviation #1
  RESOLVED.
- **Tests**: 5/5 host (preserve-table audit vs the design-note table,
  idempotence, no-op gate, field-level spot checks incl. edid_info
  NOT-preserved, corpus dump). Evidence:
  `docs/evidence/mb5b-bootparam-20261217/` +
  `tools/oracle/bootparam/README.md`.
- **Not claimed**: boot-path differential with a NON-COMPLIANT loader
  (sentinel set in the real zeropage) — unverified, custom loader
  needed (recorded; oracle leg covers the rebuild semantics
  exhaustively).

### 2026-12-17 — M-B.5c: reservation model + memory accounting (opt-in emission)

Evidence classes: impl + build + test + diff-pass (regression gate) +
diff-pass (content legs, 4 memory configurations).

- **Crate `rust/memblock`** (no_std, `#![forbid(unsafe_code)]`):
  RegionList sorted-insert + union-merge (observationally equivalent to
  the baseline gap-insertion + contiguous-merge — union form is unique;
  randomized membership-equivalence + crafted overlap/bridge/span
  tests); `page_count`/`intersect_page_count` with the PFN_DOWN(end) −
  PFN_UP(start) convention; `ingest_e820_table` bridge mirroring
  `e820__memblock_setup` (e820.c:1332-1347: RAM -> memory, non-RAM ->
  reserved). **18/18 host tests** incl. the exact golden physpages
  524157 (-m 2048) and the 64K-low intersection (15 pages). Fixed
  caller-sized arrays, NO resize — resize/NUMA/movable-node/flags/
  `memblock_alloc` recorded out-of-slice (design §3.5).
- **e820 trim primitives** (`rust/e820/src/trim.rs`): `range_update`
  (mirror of `__e820__range_update`, e820.c:476-541), `range_remove`
  (:555-608), `trim_bios_range` (setup.c:753-775); append-during-
  iteration faithful to the C loop's re-evaluated bound (appended
  portions provably skipped on re-visit). **8/8 new tests** incl. the
  golden page-0 scenario (low RAM [0,0x9fc00) -> [0x1000,0x9fc00) +
  page 0 RESERVED -> 524157 pages downstream); the existing 7 e820
  tests undisturbed (M-B.5a DIFF-PASS corpus intact). **No C-oracle leg
  yet** — oracle extension recorded as future work (design §6).
- **Payload integration**: link.ld += 8 `ferrinux_*` geometry symbols
  (address assignments only; ABI anchors .entry32@0x100000/.entry64@
  0x100200 untouched); ZP initrd constants (0x210/0x218/0x21c/0x0c0/
  0x0c4); `get_ramdisk_image`/`get_ramdisk_size` mirrors (setup.c:296-
  317, hdr|ext OR-combine); `%#010llx` formatter (kernel `number()` is
  the authority — the M-B.5a glibc-divergence finding);
  `mb5c_memory_accounting` gated on the `ferrinux.meminfo` cmdline
  flag: early reservations (64K low setup.c:819 + kernel image
  setup.c:805 via geometry symbols + initrd setup.c:349-361) ->
  `trim_bios_range` (setup.c:1031; AFTER the e820 print, BEFORE
  ingestion — printed lines stay pre-trim as the baseline prints) ->
  ingestion (setup.c:1089) -> `RAMDISK:` line (setup.c:373-374) ->
  `Memory:` line (mm_init.c:2550-2598, pre-buddy model §3.5).
- **Build**: image sha256
  `7837d37b9ccefef6c70f772ab8ab7f956c8d9ac712c4916cf7c3ba9278f4973b`
  (record `rust/dist/build-record-mb5c.json`); xtask build + header
  verification OK; cargo check clean (only the pre-existing
  `.att_syntax` warning).
- **Verification**:
  - 38/38 host tests (e820 15, memblock 18, bootparam 5).
  - **ELF geometry audit**: every `Memory:` section figure genuine —
    16K code (0x4050 = 16464 B), 0K rwdata (.data = 64 B), 0K rodata
    (.rodata = 960 B; both < 1024), 0K init (no .init section), 34K
    bss (35104 B); reserved 140K = 35 pages self-consistent (15
    64K-low∩trimmed + 19 image + 1 initrd); reservation extent
    [0x100000, 0x113920) covers .got/.pgtable(NOBITS)/.bss.
  - **Regression gate** (no flag, golden conditions q35/qemu64/2048M/
    4smp + `console=ttyS0 panic=-1`): RAN-TO-END + strict
    **DIFF-PASS** (conditions, cmdline echo, 9/9 entries, 5/5 gaps,
    all 14 e820 protocol lines byte-exact) + ZERO RAMDISK/Memory:
    lines — the gated block is a true no-op. Capture
    `tests/golden/ferrinux-mb5c-reg.log{,.meta}`.
  - **Flagged boots x4** (design §5.3 variation matrix COMPLETE:
    -m 256/512/2048/4096; fresh baseline-side golden
    `tests/golden/reference-m256-boot.log{,.meta}`): RAN-TO-END x4;
    new tool `tools/tests/check_meminfo.py` content parity
    **DIFF-PASS x4**: RAMDISK content identical (per-config placement
    0x0ffcf000/0x1ffcf000/0x7ffcf000/0x7ffcf000), format structure
    identical, Memory: totals identical (261620K/523764K/2096628K/
    4193780K), and totals == e820-derived physpages from EACH log's
    own printed map on BOTH sides (65405/130941/524157/1048445 pages,
    page-0 trim applied). Captures
    `tests/golden/ferrinux-mb5c-flag{,-m256,-m512,-m4096}.log{,.meta}`.
    Evidence: `docs/evidence/mb5c-memblock-20261217/`.
- **Recorded divergences (design §3.5/§6)**: pre-buddy
  available = total − reserved (modeled upper bound; golden
  available+reserved != total by 3284-4452K = buddy/allocative
  overhead — figures REPORTED not hard-checked); section figures
  image-specific; reserved undercounts (no buddy overhead;
  brk/setup_data/bios/snb NOT modeled); initrd easy-case only (no
  relocate branch; `phys_initrd_*` fallback never set); cmdline flag
  detection = substring scan (recorded simplification); payload
  records ts 0.000000 (no timekeeping) — content parity is the check.
- **Transparency (tool-side incidents, not kernel defects)**:
  check_meminfo.py first draft false-FAILed [2] x3 (CRLF trailing \r
  vs the re-emitted template; [1] had passed only because both sides
  carried the \r) — fixed via rstrip BEFORE any verdict was recorded.
  Binary-name spelling hazard recurred: the release ELF is
  `ferrinux-x86-64` (hyphens); typed `ferrinux-x86_64` lookups failed
  (the M-B.4 recorded class) — resolved by byte-level ls/od; no
  functional impact (builds/xtask always used real paths).
- **Not claimed**: buddy allocator figures; NUMA multi-node; initrd
  relocate branch; memory configurations beyond the four; the
  C-oracle leg for the trim primitives (future work) — SUPERSEDED by
  the addendum below (leg landed same day).

### 2026-12-17 — M-B.5c addendum: C-oracle leg for the e820 trim primitives

Evidence classes: diff-pass (host oracle leg). **No kernel/payload code
changed** (host-side tooling + tests only; image remains
`7837d37b…973b`, no rebuild needed).

- Closes the verification gap recorded at M-B.5c close-out (design §6
  future work): `tools/oracle/e820/` extended with five real frozen
  fragments — `e820_print_type` (e820.c:190-203),
  `__e820__range_update` (:475-541 — TWO-LINE signature → generator
  `pre_lines=1` support + a loud declaration-continuation guard),
  `e820__range_update` wrapper (:543-546), `e820__range_remove`
  (:555-608), and `trim_bios_range` (**setup.c:753-774** — a second
  source file; per-item `"source"` provenance replaces the single
  `source_file` key). Preamble provides `<limits.h>` (ULLONG_MAX for the
  overflow clamps e820.c:484/:560; the real kernel gets it via the
  linux/kernel.h → limits.h chain — the bootparam-oracle pattern: the
  includer supplies the environment).
- **Harness** (`oracle_main.c`): three new scenario kinds
  (`updaterange`/`removerange`/`trim`); grammar `U`/`D` lines (sscanf
  extended to 5 tokens; U requires 4 operands); stubs — `printk`/
  `KERN_DEBUG` no-op (the KERN_DEBUG traces e820.c:488/:563 are not
  part of the observable table state; the pr_err table-full capture is
  unchanged), `max`/`min` macros, `BIOS_BEGIN`/`BIOS_END` (types.h:96-97)
  + `PAGE_SIZE` (x86 PAGE_SHIFT via CONFIG_PAGE_SHIFT: arch/Kconfig:1393
  + reference build `.config:872` + `autoconf.h:21` + vdso/page.h:13 →
  4096). Same values as `rust/e820/src/trim.rs`, each side pinned to
  its own citation.
- **Corpus** (`scenarios.txt`): +16 scenarios (37 → 53): golden page-0
  trim; page-0-not-RAM identity; BIOS-as-RAM split+remove; BIOS-already-
  RESERVED (the filter path inside the composed trim); update branches
  (fully-covered / straddle / partial-head / partial-tail / no-match);
  sequential multi-U; overflow clamp (start+size wrap → ULLONG_MAX−start);
  remove branches (fully-covered zeroing / type filter / straddle
  head+tail / BIOS range); sequential multi-D. Documented discipline:
  the `__e820__range_add` table-full pr_err path is NOT exercised by
  trim kinds (headroom kept; the Rust side discards range_add's bool by
  the same documented invariant — a table-full scenario would diverge
  by construction; the differential is the guard).
- **Rust runner** (`tests/e820_tests.rs`): same grammar + execution
  arms; entry-point equivalence documented (the C wrappers operate on
  the global `e820_table`; the Rust functions take the caller's
  table+nr — the same observable surface); `updaterange` R = decimal sum
  of the returned updated-byte counts (both sides); golden page-0
  sanity assertion added (page-0 RESERVED + low RAM [0x1000, 0x9fc00)).
- **Verdict: DIFF-PASS — 928 dump lines identical (53 scenarios)**:
  the REAL frozen e820.c trim fragments + the REAL setup.c
  `trim_bios_range` composition vs the Rust mirror. Empirically
  validates the append-during-iteration equivalence argument (C loops
  re-evaluate `nr_entries` while `__e820__range_add` appends; appended
  portions are re-visited but always skipped — type gate for new_type
  portions, no overlap for same-type tails at `>= end`). Deterministic
  across two runs (the close-out run + the evidence run).
- **Docs**: oracle README (extension + verdicts + stub citations);
  design note §4 status + §6 ledger (item moved REMAINING → LANDED);
  evidence `docs/evidence/mb5c-trim-oracle-20261217/` (README + run log
  + both dumps + provenance.json, 13 fragments).
- **Not claimed**: table-full drops DURING trim operations (discipline
  above); any boot-side change (none needed — no kernel code touched).

### 2026-12-17 — M-B.6a: image milestone design note (compressed boot)

Evidence classes: design artifact (no impl/build/test claimed).

- `docs/design/x86-compressed-boot.md` written per the slice rule
  (baseline citations first, all line-verified against the frozen tree
  this session): image composition (bzImage = pad4k(setup) || DECOMPRESSOR
  image, boot/Makefile:64-69; decompressor linked at 0 PIE + rva()
  convention); the kbuild bare-`vmlinux`-resolves-to-main-kernel fact
  (settled with nm/size evidence: compressed/vmlinux.bin = 44,740,128 =
  stripped MAIN kernel; voffset.h = main-kernel VAs); piggy format
  (mkpiggy.c:40-67 — ilen = FULL file size because fread advances the
  position; olen = trailing LE u32 ISIZE; reference nm values
  z_input_len=15,395,950=file size, z_output_len=45,580,128=bin+relocs);
  gzip rule (`-n -f -9`, Makefile.lib:339-340, trailer is gzip's own
  CRC32+ISIZE); decompressor boot flow (head_64.S startup_32/64, %rbp
  target incl. the !RELOCATABLE fixed-LOAD_PHYSICAL_ADDR shape :314-322,
  init_size stack arithmetic :325-333, extract_kernel call + jmp *%rax
  with %rsi=zp :466-480); extract_kernel full sequence (misc.c:407-536:
  KASLR_FLAG clear, sanitize, console_init gating — early console silent
  under golden conditions, PROVEN by the golden log + early_serial_
  console.c:117-157); decompress_kernel/parse_elf/handle_relocations
  (backward walk, trailing reloc table format, delta/map arithmetic,
  !NEED_RELOCS no-op); kaslr choose_random_location (:864-910) + the
  !RANDOMIZE_BASE empty stub (misc.h:104-115); error() hlt-loop shape;
  INIT_SIZE formula (header.S:496-522) ARITHMETIC-VERIFIED against the
  reference build (46,231,552 exact); reference header decode (payload_
  offset/length = ZO_input_data/gz-size, pref_address = 0x1000000,
  syssize = decompressor paras, handover/kernel_info = ZO offsets).
- Slice decisions D1-D12: stub crate at 0x100000 reusing the M-B.1-proven
  entry mechanics; deterministic destination = payload link base
  (baseline's own !RELOCATABLE shape); payload relinked at 0x1000000
  (PAYLOAD_BASE via link.ld DEFINED() ternary + xtask --defsym); flat
  payload + constant entry offset 0x200 (64-bit ABI); handoff = the
  64-bit boot protocol contract (entry64 verified self-contained);
  stub mirrors sanitize + KASLR_FLAG clear only (D5 deferral records);
  static stub stack; init_size per formula (unit-tested vs the reference
  arithmetic); header fields D8 (pref_address deviation from setup.S:58-60
  RESOLVED for this layout); piggy via generated include + global_asm
  .incbin; host gzip = baseline invocation; error = silent hlt loop;
  uncompressed variant preserved (--layout flag, regression differential).
- Sub-units: M-B.6a (this note) / M-B.6b (impl + host tests) / M-B.6c
  (boot verification ×4 configs + regression + evidence). 12-item
  deviation ledger with triggers (§5).

### 2026-12-17 — M-B.6b: compressed-boot image pipeline (stub + piggy + xtask layout)

Evidence classes: impl + build + test + smoke-boot observations
(formal M-B.6c verification follows).

- **`rust/decompress-boot/`** (STANDALONE crate — workspace `exclude`:
  its piggy source is xtask-generated per build with an absolute blob
  path, so workspace-wide cargo invocations must not compile it; the
  boot-x86_64 precedent applies): the decompressor boot stub = the
  compressed-layout image payload at 0x100000. entry32/entry64 mirror
  the M-B.1-proven mechanics (= baseline head_64.S startup_32/64
  primitives: GDT/segments/stack, LM check, PAE + 6-page identity page
  tables [0,4GiB), long-mode switch; stub .entry32 = 0xd1 ≤ 0x200 ABI
  slot, asserted). Rust orchestration mirrors the extract_kernel/
  decompress_kernel observable subset (D5): KASLR_FLAG clear
  (misc.c:413-414, bootparam.h:14) + sanitize_boot_params (misc.c:417,
  rust/bootparam — idempotent with the payload's own) + `gunzip_to`
  (rust/decompress-gz) of the piggy blob → PAYLOAD_BASE 0x1000000 (the
  baseline's non-relocatable destination shape, head_64.S:314-322) +
  `handoff64` jmp to payload+0x200 with %rsi=zeropage (head_64.S:
  476-480; SysV argument registers — no inline-asm register hazards).
  Silent by design (D5 — the baseline's early console is silent under
  golden conditions, PROVEN); error path = silent hlt loop (D11,
  baseline error() shape error.c:17-25, text omitted; unreachable —
  build-time generation + round-trip gate). Superset guards recorded
  (blob span cross-check; full-output-length check — baseline tests
  only `< 0`).
- **Piggy (D9)**: xtask generates `src/piggy_gen.rs` (gitignored;
  build_info_gen pattern): PIGGY_INPUT_LEN = gz FILE size (the mkpiggy
  ilen = ftell-AFTER-fread fact — verified against the reference nm
  z_input_len = 0xEAEC6E = 15,395,950 = file size) + PIGGY_OUTPUT_LEN =
  payload.bin size + global_asm `.incbin` blob in `.rodata..compressed`
  with input_data/input_data_end (mkpiggy.c:52-61 mirror; stub link.ld
  places the blob immediately after the head sections — baseline
  input_data == _ehead == 0x2c4 adjacency preserved).
- **Compression (D10)**: host `gzip -n -f -9` = the baseline KGZIP
  invocation (scripts/Makefile.lib:339-340); trailer = gzip's own
  CRC32+ISIZE; gunzip_to ignores the trailer (M-B.4 semantics).
- **Payload relink (D3)**: link.ld base = `PAYLOAD_BASE` (xtask
  `--defsym`, probe-verified with rust-lld before adoption). **BUG
  found+fixed on the first compressed build**: the M-B.1 absolute
  `. = 0x100200` moved the location counter BACKWARD for base
  0x1000000 (lld: "output file too large: 2^64−248") — now
  `. = PAYLOAD_BASE + 0x200`; the uncompressed build re-verified
  afterwards (ABI asserts parameterized by base).
- **xtask**: `--layout compressed (DEFAULT, D12)|uncompressed`; stub
  build + symbol collection + ABI asserts; **INIT_SIZE formula**
  (header.S:496-522 mirror, D7) + 4 unit tests INCLUDING the reference
  arithmetic (46,231,552 exact from the reference build's ZO/VO
  values); header patches (pref_address = 0x1000000 @0x258 u64,
  payload_offset = input_data−base @0x248, payload_length = gz size
  @0x24c, syssize = ceil(stub/16) @0x1f4, init_size @0x260);
  compressed field checks (blob magic 1f 8b at the header-declared
  offset, offset+length ≤ stub, init_size == formula, pref_address ==
  base); **image-level round-trip** (blob extracted from the ASSEMBLED
  image, gunzip, byte-exact vs payload.bin — ran on every build).
- **Pre-existing defect FOUND (transparency)**: the record-JSON
  `header_fields` emitted bare strings inside `{}` with a trailing
  comma — **ALL build records before mb6b are invalid JSON** (frozen
  historical artifacts left untouched, noted here; contents were
  human-readable). Generator fixed (proper array + join); mb6b records
  validate.
- **Smoke verification** (formal M-B.6c evidence follows):
  uncompressed regression strict **DIFF-PASS**; compressed strict
  **DIFF-PASS** + stub silence (zero extra lines in the capture);
  compressed FLAGGED content **DIFF-PASS** (RAMDISK identical; total
  2096628K = 524157 pages == e820-derived both sides; reserved 140K
  invariant — the image span moved with the base, count unchanged);
  workspace tests 53 pass; xtask tests 4/4.
- Records: `build-record-mb6b.json` (compressed; image
  `3db4d4ca…9db6` at commit time), `build-record-mb6b-uncompressed.json`.
- **Not claimed**: formal ×4-config evidence (M-B.6c next); boot under
  non-QEMU loaders; byte-identical images across builds (the banner
  timestamp is a per-build metadata field — comparison policy
  normalizes; reproducibility = recorded process/inputs).

### 2026-12-17 — M-B.6c: compressed-boot image formal verification

Evidence classes: **diff-pass** (5 QEMU boots × comparator legs) +
**build** (recorded image + round-trip gate).

- **Image**: `rust/dist/ferrinux-mb1-x86_64.bin` sha256
  `e10d0a538ff0493feb2afa1e703399f5be4ee356e9c6791f52390fa296866ac0`,
  record `rust/dist/build-record-mb6c.json` (valid JSON — first
  generator-fixed record; header_fields a proper array). Default
  compressed layout. Build log:
  `docs/evidence/mb6-compressed-boot-20261217/xtask-build.log`.
  Image-level round-trip gate: blob@image+0x1230 (5,740 B gz) →
  gunzip → 17,504 B byte-exact vs payload.bin.
- **5 boots, ALL RAN-TO-END** (isa-debug-exit; q35/qemu64 TCG, 4 smp,
  golden initramfs, 30 s):
  - strict protocol compare (comp-2048, golden conditions):
    **DIFF-PASS** — conditions equivalence 7/7 meta fields, e820 9/9
    entries + 5/5 gap ranges, banner version identity 7.3.9,
    Command line/RAM-map/all 14 protocol lines byte-exact; **stub
    silence confirmed** (zero extra lines — D5 assumption proven).
  - gated content parity (flag-{2048,m256,m512,m4096}):
    **DIFF-PASS ×4** — RAMDISK content identical incl. per-config
    placement; format identical; totals identical
    (261620K/523764K/2096628K/4193780K) == e820-derived physpages on
    BOTH sides (65405/130941/524157/1048445); replacement-side
    av+res==total invariant HOLDS (reserved 140K — the image span
    moved with PAYLOAD_BASE, count unchanged). Every M-B.5c content
    result survives the compressed layout.
- **Evidence**: `docs/evidence/mb6-compressed-boot-20261217/` (README +
  boot-compare-report.txt + meminfo-compare-m*.txt ×4 + xtask-build.log
  + build record copy). Goldens: `tests/golden/ferrinux-mb6c-{comp-
  2048,flag-2048,flag-m256,flag-m512,flag-m4096}.log{,.meta}` (5 pairs;
  meta records the image sha).
- **Defects found during close-out (transparency)**: (1) record-JSON
  generator defect (pre-existing; found at M-B.6b — ALL pre-mb6b
  records invalid JSON; frozen artifacts left untouched); (2) meta-
  naming bug in the close-out chain: qemu-logs names per-run meta
  `<tag>.log.meta` but the copy/compare chain used `${C%.log}.meta` →
  the FIRST formal compare recorded check [1] as SKIPPED (meta not
  supplied) and the golden-copy chain aborted after pair 1. Both
  re-run with correct naming: boot-compare-report.txt is the corrected
  complete run (check [1] PASS 7/7); the 4 meminfo reports regenerated
  with full stdout (self-contained evidence). The earlier (incomplete)
  run's verdicts were content-identical — only check [1] was missing.
- **Docs updated**: tests/golden/README.md index (mb6c entries);
  design note §3 statuses (M-B.6a/b/c ACHIEVED); x86-boot-slice.md
  deviation notes (uncompressed-payload deviation RESOLVED by M-B.6 —
  compressed is the xtask default; the M-B.1 fixed-0x100000 payload
  address aspect resolved for the compressed layout: payload now at
  the baseline pref_address 0x1000000); status-map.json (impl_paths +
  evidence incl. the trim-oracle evidence MISSED at its own close-out
  + notes M-B.5c-addendum/M-B.6a/b/c); rust/README.md (full crate
  table + `--layout` + compressed pipeline description).
- **Not claimed**: boot under non-QEMU loaders (no real BIOS/UEFI
  here — D1 scope); byte-identical images across builds (banner
  timestamp is a per-build field — comparison policy normalizes).

**M-B.6c addendum 2026-12-17: formal uncompressed regression capture
LANDED** (the optional future work noted at close-out). Build
`--layout uncompressed --record build-record-mb6c-uncompressed.json`
(image `cf46cca3…02c8d`; payload.bin direct at 0x1000, no stub/piggy);
2 boots both RAN-TO-END: strict protocol compare **DIFF-PASS**
(conditions 7/7 — correct `<tag>.log.meta` naming; e820 9/9 + gaps 5/5;
all 14 protocol lines byte-exact) + flagged content (2048)
**DIFF-PASS** (total 2096628K == 524157 pages both sides). Goldens
`tests/golden/ferrinux-mb6c-uncomp-{reg,flag-2048}.log{,.meta}`;
reports + record copy in the mb6 evidence dir; evidence README
addendum section. Conclusion: the M-B.6 pipeline changes did not
perturb the uncompressed regression layout — the layout flag selects
genuinely independent image shapes, both verified.

### 2026-12-17 — M-B.7a: initrd relocate branch — design analysis + memblock allocation primitives

Evidence classes: **impl** (design note + crate) + **test** (39 host tests,
workspace green).

- **Design analysis** (`docs/design/x86-memory-slice.md` §3.6 — new):
  line-verified baseline call graph for the `reserve_initrd` HARD path
  (setup.c:363-390 → `relocate_initrd` :319-347 →
  `memblock_phys_alloc_range` memblock.c:1624-1633 →
  `memblock_alloc_range_nid` :1559-1610 → `memblock_find_in_range_node`
  :308-329 → `__memblock_find_range_top_down` :264-291 →
  `__next_mem_range_rev` :1365-1440; `memblock_phys_free` :988-1005
  early-boot branch → `memblock_remove_range` :872-885). Key facts pinned:
  **TOP-DOWN allocation policy** (`memblock.bottom_up = false` is the ONLY
  writer in the kernel proper — memblock.c:138 initializer; the only
  `memblock_set_bottom_up` callers are the KUnit tests under
  tools/testing/memblock/ — grep-verified); free ranges = memory minus
  reserved (lockstep gap iterator semantics); the code-authoritative
  `max_pfn_mapped` (init.c:510 takes max over EVERY mapped range — the
  setup.c:64-65 "above 4 GB" comment is STALE relative to the code);
  ordering `init_mem_mapping` (:1138) BEFORE `reserve_initrd` (:1185);
  `pfn_range_is_mapped` containment convention (init.c:517-527,
  exclusive-end). SEVEN slice model decisions recorded with triggers
  (mapped predicate over memblock.memory; alloc bound = highest-region
  end; top-down policy; copy_from_early_mem = success model; panic paths
  = fail-loud marker model + deviation trigger panic/console unit;
  emission precedent record(); hard path BOOT-UNREACHABLE under the
  fixed QEMU harness — QEMU always places the initrd inside RAM — so the
  C-oracle leg (M-B.7c) is the differential evidence and boot level is
  regression-only).
- **`rust/memblock/src/alloc.rs`** (new): `FreeRangesRev` (literal
  transcription of `__next_mem_range_rev` — lockstep idx_a/idx_b state
  machine, gap computation, advance rule, end signal), `find_range_top_down`
  (clamp + faithful `this_end < size` skip + `round_down(this_end - size,
  align)` candidate + `cand >= this_start` acceptance), `find_in_range_node`
  (start = max(start, PAGE_SIZE) first-page avoidance, end = max(start,
  end), top-down policy), `alloc_range` (the `memblock_alloc_range_nid`
  slice: MEMBLOCK_NONE flags, `!align` → SMP_CACHE_BYTES = 64 fallback
  [reference defconfig CONFIG_X86_L1_CACHE_SHIFT=6; its dump_stack() not
  modeled — recorded], reserve-on-success via `RegionList::add`, NoRoom →
  0 fallthrough mirroring the -ENOMEM path, prep_allocation = slice
  no-ops), `phys_free` (early-boot branch = `RegionList::remove`),
  `highest_region_end` + `range_is_mapped_model` (the recorded models).
  Every out-of-slice item recorded with citations (bottom-up search +
  ascending twin, NUMA/movable-node, MIRROR/KHO flags, current_limit
  sentinel pump-up, array resize, kmemleak, accept_memory SEV/TDX,
  dump_stack, post-buddy phys_free branch, slab-available kzalloc
  fallback).
- **Tests**: `alloc_tests.rs` — 21 tests, each citing the frozen rule it
  pins (iterator transcriptions incl. straddling/multi-reservation/empty
  shapes + a boundary-sampling independent cross-check; golden-geometry
  top-down sequences; the faithful end<size skip; alignment rounding;
  first-page avoidance; inverted-range normalization; NoRoom non-mutation;
  phys_free excision/split incl. the golden initrd extent; the two model
  predicates at their boundaries). **Two hand-derived expectations were
  wrong on first run and corrected against the baseline**: adjacent
  allocations MERGE (baseline `memblock_merge_regions` merges same-flags/
  node neighbors — memblock.c:535-560; the crate was right, the test
  expectation was wrong), and an excision reaching a region's end leaves
  no upper fragment. memblock crate 39/39 (18 existing + 21 new);
  workspace 78 tests green; zero warnings (two pre-existing dead-code
  warnings in memblock_tests.rs cleaned). Payload rebuild verified
  against the extended crate (image round-trip gate passes; check image
  `b0ee7874…c179b`, record not kept — verification-only build).
- **Not claimed**: hard-path boot evidence (unreachable under the fixed
  harness — M-B.7c oracle leg pending); payload integration (M-B.7b
  next); universal equivalence (finite tests).

### 2026-12-17 — M-B.7b/c: payload hard-path integration + C-oracle differential (remove() defect found + fixed)

Closes M-B.7 (initrd relocate branch). Commits: M-B.7b (payload +
citation fixes), M-B.7c (oracle + defect fix + evidence).

- **M-B.7b payload integration** (`rust/kernel-x86-64/src/main.rs`):
  `mb5c_memory_accounting` grows the reserve_initrd HARD path
  (setup.c:379-389, design §3.6 decisions 1-5): mapped-predicate check
  over the memory list; on !mapped → relocate_initrd model
  (area_size = PAGE_ALIGN(size) :324; bound = highest_region_end =
  PFN_PHYS(max_pfn_mapped) decision 2, init.c:510 code-authoritative;
  alloc_range top-down; reloc==0 → `panic_model_no_ramdisk_room`
  fail-loud marker + hlt (decision 5, M-B.5d trigger recorded);
  print order = baseline: Allocated (:336-337) before copy, Move
  (:343-346) after; copy_from_early_mem = success model decision 4;
  phys_free of the old reservation :389). Build clean (payload
  17504→22512 B; round-trip gate passes). Boots
  `ferrinux-mb7b-reg` + `ferrinux-mb7b-flag-2048` (golden conditions,
  2048M): both RAN-TO-END; strict protocol DIFF-PASS (conditions 7/7,
  e820 9/9 + gaps 5/5, 14 protocol lines byte-exact) + content
  DIFF-PASS (RAMDISK identical, total 2096628K == 524157 pages,
  invariant holds); **easy-path silence confirmed** (zero
  relocate/panic lines — decision 7: hard path boot-unreachable under
  the fixed QEMU harness). Section figures shifted 140K→144K reserved
  (image growth +5008 B — §3.4 image-specific class, recorded).
- **M-B.7c C-oracle** (`tools/oracle/initrd-relocate/`):
  generate_oracle.py extracts **34 frozen fragments** (memblock.h
  inlines; memblock.c list engine + allocator; setup.c flow functions
  get_ramdisk_image/size + relocate_initrd + early_reserve_initrd +
  reserve_initrd; init.c pfn_range_is_mapped) with per-fragment
  sha256 provenance; dual-definition sites (early_reserve_initrd/
  reserve_initrd ×2 in setup.c) selected by recorded occurrence index
  (plain variant — CONFIG_HAVE_INITRD_EARLY not set). Harness:
  LP64-equivalent typedefs + struct mirrors (compile-verified against
  the fragments), config facts pinned from the reference defconfig,
  loud-abort stubs (double_array/bottom-up/kzalloc/virt_to_phys/
  __free_reserved_area/__memblock_find_range_bottom_up), printk
  capture with level-prefix strip, panic → canonical message record +
  longjmp, copy stub → success. Corpus: **18 scenarios** (golden easy
  2048/256 reproducing the boot-captured RAMDISK line verbatim,
  zero-padding formatter path, top-down relocate + fragmented +
  undersized-top-skip, panic ×2, empty-memory sentinel coincidence,
  3 guard conditions, phys_initrd fallback ×2, ext >32-bit,
  straddle-gap, >4G memory, initrd-in-64K surgery, unaligned size).
  Every scenario hand-derived first; the C oracle matched EVERY
  derivation (0x7ffdd000/0x7ffbf000 candidates, 0x1000 skip, panic
  sizes 8192/4096, padded 0x00002000).
- **DEFECT FOUND + FIXED by the differential**: first Rust run 17/18 —
  scenario `hard-initrd-in-64k` exposed that the M-B.5c
  `RegionList::remove` single-pass write-index reconstruction CLOBBERED
  unread slots when a region split into two fragments and `w` caught
  up to `r` (three identical fragments instead of the excision
  result). Latent since M-B.5c ("provided for completeness", never
  exercised; boot-unreachable — decision 7). Fix: faithful two-phase
  port (`memblock_isolate_range` split dance incl. the idx-- reprocess
  + descending `memblock_remove_region`, memblock.c:812-870/:364-379/
  :872-885 → region.rs); in-place safe by construction (right-shift
  insert / left-shift remove). `remove` now returns
  `Result<(), MemblockError>` (fixed-array NoRoom bound, add()
  precedent); `phys_free` discards the Result exactly as the baseline
  caller does (setup.c:389). Pinned by `remove_split_clobber_regression`
  (the exact scenario input). Post-fix: **18/18 scenarios byte-
  identical (159 dump lines)**; crate 41 tests + workspace 80 green,
  zero warnings.
- **Runner + docs**: run.sh (e820 pattern; -Wno-format/-Wno-unused-
  variable documented harness-induced; end_rgn maybe-uninitialized
  from the FROZEN add_range flow deliberately NOT suppressed —
  hand-verified benign: two-pass repeat structure assigns end_rgn at
  both nr_new++ sites whenever insert, merge reachable only on pass 2
  where every increment assigned it); README.md (provenance, harness
  design, corpus discipline, design boundary incl. mirror-vs-payload
  layering residual + union-coverage list comparison + sentinel
  coincidence); design §6 ledger updated (initrd-relocate → LANDED
  M-B.7; brk/setup_data/bios/snb remain); status-map arch+mm updated;
  citation-accuracy residual fixes (design doc + alloc_tests +
  oracle_main.c line ranges re-verified against the frozen tree).
- **Evidence** `docs/evidence/mb7-initrd-relocate-20261217/`:
  oracle dumps + provenance + run log; boot captures
  tests/golden/ferrinux-mb7b-{reg,flag-2048}.log{,.meta};
  boot-compare-report.txt (strict DIFF-PASS) +
  meminfo-compare-m2048.txt (DIFF-PASS).
- **Not claimed**: boot-reachable hard-path execution (decision 7 —
  custom loader trigger recorded); copy_from_early_mem content
  movement (decision 4); the real panic path (decision 5 — M-B.5d
  trigger); universal equivalence (finite tests).

### 2026-12-17 — M-B.8: the four setup.c reservation flows (probe-verified + implemented)

Closes the §6 ledger item "brk/setup_data/bios/snb reservations not
modeled". Design note §3.7 (line-verified call graph + probe results +
decisions D1-D5). Commit: M-B.8 main (this entry); C-oracle leg =
M-B.8 addendum (pending, M-B.5c pattern).

- **Analysis (§3.7)**: setup_arch skeleton verified — early_reserve_memory
  (:972 → :805 image [modeled] → :819 64K [modeled] → :821
  early_reserve_initrd [modeled] → :823 setup_data → :825 bios → :826
  snb) → e820__memory_setup → e820_add_kernel_range :1030 → trim_bios_range
  :1031 [modeled] → early_alloc_pgt_buf :1078 → reserve_brk :1085 →
  e820__memblock_setup :1089 [modeled] → reserve_initrd :1185 [modeled] →
  initmem_init :1203. RESERVE_BRK mechanism decoded: static entries are
  LINKER CAPACITY declarations only (no code references __brk_* by name —
  grep-verified; head64.c:181-182 zeroes .brk); runtime extend_brk
  callers before :1085 = early_alloc_pgt_buf (init.c:188-197) +
  alloc_low_pages fallback (init.c:148) — page-table domain.
  reserve_bios_regions gate decoded: platform-quirks.c:14-20 sets it 1
  ONLY for X86_SUBARCH_PC (= 0, bootparam.h:205), at head64.c:300
  (before setup_arch). snb gate: early_pci_allowed true by default
  (pci_probe common.c:24-25, no pci= options in the harness) + PCI 0:2.0
  vendor/device check (setup.c:683-716).
- **Probe instrument (`mb8_probe`, gated `ferrinux.probe`, stays
  in-tree)**: raw gating facts in ONE boot — setup_data head,
  hardware_subarch, 0x40E/0x413 firmware words + the ebda.c arithmetic
  result, PCI 0:2.0 vendor/device (0xCF8/0xCFC — new outl/inw helpers,
  direct.c mechanism cited). Two captures (pre-implementation + final
  image): values IDENTICAL (image-independent firmware facts).
  QEMU monitor `info pci` one-off: 0:2.0 = Ethernet 8086:10d3 (the
  default NIC — e1000 family); full bus-0 topology captured.
- **Probe values → decisions**: setup_data head 0 → flow 1 no-op on
  QEMU (D1: full walk implemented — loader-dependent real code;
  early_memremap-failure branches unmodelable/recorded, trigger =
  early_ioremap unit; no cycle protection — loader-trusted, mirrored).
  subarch 0 → bios gate OPEN (D2: verbatim) — bios_kb 639 → 639<<10 =
  0x9FC00 > BIOS_START_MAX → clamp 0x9F000; ebda 0x9FC0<<4 = 0x9FC00
  NOT < bios_start → no pull-down; reserve [0x9F000, 0x100000) = 97
  pages. **Cross-validation**: that span = pfn [159, 256) = the golden
  "zone DMA: 97 pages in unavailable ranges" (§3.5's open 97 — the
  structural explanation: e820 RAM ends 0x9fc00 (page 159 partial →
  memory page coverage ends pfn 158), BIOS reservation starts pfn 159;
  the zone mechanism itself = zone unit). snb: 0x10d3 ∉ snb_ids → gate
  FALSE (D3: gate + bad_pages loop implemented for gate-open hardware;
  print paths recorded — no printk infrastructure, no control-flow
  effect). brk: D4 recorded NO-OP (no brk mechanism in the slice; the
  stub page tables = image layout M-B.6 D4/D10; trigger = page-table
  unit).
- **Boot visibility verified, as predicted**: the BIOS reservation adds
  0 pages to reserved∩memory (intersection [0x9F000, 0x9fc00) = partial
  page 159: pfn_down(0x9fc00) = 159 = pfn_up(0x9F000); intersect_page_count
  semantics). The mb8 flag-2048 figures moved vs mb7b (code 20K→27K,
  reserved 144K→152K) PURELY from image growth (§3.4 class). Model
  value of flow 2 = reserved-LIST fidelity (future allocations keep
  [0x9F000, 0x9fc00) out of region A's free part).
- **Boots** (final image 17b9cd40...290e, round-trip gate passes):
  ferrinux-mb8-reg strict DIFF-PASS (conditions 7/7, 14 protocol lines
  byte-exact, ZERO emission — flows are meminfo-gated) +
  ferrinux-mb8-flag-2048 content DIFF-PASS (RAMDISK/format/total/
  invariant) + probe captures ×2 RAN-TO-END. Workspace tests green
  (payload crate unchanged test-wise; memblock 41 + workspace 80 from
  M-B.7c stand).
- **Evidence** `docs/evidence/mb8-reservation-flows-20261217/`: probe
  captures ×2 + metas, monitor info-pci capture, boot-compare-report
  (strict), meminfo-compare-m2048, README; goldens
  tests/golden/ferrinux-mb8-{reg,flag-2048}.log{,.meta}. Design §6
  ledger updated (brk/setup_data/bios/snb → LANDED M-B.8); status-map
  arch updated.
- **Not claimed**: the C-oracle differential leg (M-B.8 addendum
  pending — synthetic variations: snb gate open, setup_data chains,
  bios edge cases); the early_memremap-failure branches; the SNB print
  paths; reserve_brk with a real brk mechanism; universal equivalence
  (finite tests).

### 2026-12-17 — M-B.8 addendum: C-oracle leg for the four reservation flows

Closes the M-B.8 oracle leg (M-B.5c addendum pattern). Commit: M-B.8
addendum. No kernel code changed.

- **Oracle** `tools/oracle/reservation-flows/`: generate_oracle.py
  extracts **16 frozen fragments** (memblock.h reserve + region-node
  inlines [NUMA occurrence 0]; memblock.c cap_size/insert_region/
  merge_regions/add_range/__memblock_reserve; platform-quirks.c
  x86_early_init_platform_quirks — the REAL gate fragment; setup.c
  reserve_brk + setup_data walk + snb_gfx_workaround_needed +
  trim_snb_memory; ebda.c reserve_bios_regions; bios_ebda.h
  get_bios_ebda) with per-fragment sha256 provenance. Harness: fw_low
  [0,0x1000) identity window (0x40E/0x413), sd_buf setup_data window
  [0x300000,0x310000) with bounds-checked early_memremap (loud-abort
  out-of-window), corpus-served PCI config + early_pci_allowed, brk
  globals, printk capture, CONFIG_NUMA/PCI=y (reference defconfig).
- **Corpus** (20 scenarios, every one hand-derived first — derivations
  pinned in scenarios.txt + the Rust test assertions): QEMU-actual
  composition (probe facts → [0x9F000,0x100000) = 97 pages — the
  boot-evidence cross-validation at oracle level); bios clamp (640),
  min-boundary (128 = MIN kept), below-min, ebda pull-down (0x90000
  < 0x96000), ebda zero, ebda above, gate closed (XEN + LGUEST); snb
  open (0x0102 + 0x0116) / closed (vendor / device / early_pci);
  setup_data single / chain / INDIRECT-target (normal + nested-
  INDIRECT); combined; brk no-op (slice state); overlap-merge (the
  real engine merges B + bios).
- **Result**: C oracle matched EVERY hand derivation; the Rust side
  (crate primitives + labeled flow mirror, `reservation_flows_oracle_
  dump.rs`) **DIFF-PASS 102/102 dump lines, 20/20 scenarios** first
  full run (two assertion-side arithmetic slips in MY hand pins —
  0x61000-vs-0x7000 and the 0x20050000 decimal — caught by the test
  itself before any dump comparison; the oracle and the mirror were
  correct throughout).
- **Runner hardening** (both oracle runners): `--test <target>`
  filters instead of the shared test NAME (the two dump tests are both
  named scenario_corpus_differential_dump — a name filter runs both
  and the last writer clobbers the shared dump path). Both pipelines
  re-verified: reservation-flows 102 lines, initrd-relocate 159 lines
  (no regression from the filter change).
- **Citation-accuracy pass** (main + this commit): the M-B.8 analysis
  citations were re-verified against the frozen tree and corrected in
  the design doc + payload comments (ebda.c:51/53-54/74-75/82-83/86/
  93-94/97 + function range 56-98; setup.c walk 569-607 with :587/
  :589-602/:600-601/:593-596; snb 683-713 with :688-696/:702-710/
  :746-750/:747-749; bios_ebda.h:10-19; setup_data.h:27-32/:35-40;
  init.c:187-197/:177-185; setup.h:121-123/:149-157).
- **Evidence**: oracle-run.log + oracle-dump.txt + rust-dump.txt +
  oracle-provenance.json copied into
  `docs/evidence/mb8-reservation-flows-20261217/`; README addendum
  row; design §6 ledger LANDED entry; status-map arch updated.
- **Not claimed**: the early_memremap-failure branches (unmodelable
  both sides — recorded); the SNB print paths (payload silence
  recorded); reserve_brk with unequal globals (out-of-corpus — D4);
  universal equivalence (finite tests).

### 2026-12-17 — M-B.9a: zone/memmap emission unit — design analysis (design §3.8)

Phase 3.1 remainder (the §3.5-unresolved 1/97/33-page ranges). Analysis
only — no code changed. All citations verified against the frozen tree
(d88db0afb) this session.

- **Frozen chain mapped**: setup_arch e820 walk (setup.c:1046/:1069-1072,
  e820.c:860-894 `last_pfn` print :891-892 per call) → initmem_init
  (:1203 → x86_numa_init numa.c:232-247) → paging_init max_low_pfn
  override (init.c:799-803) → start_kernel mm_core_init_early
  (init/main.c:1023 → mm_init.c:2625-2636) → free_area_init (:1761-1850:
  span loop :1768-1787, Zone ranges print :1793-1808, Movable header
  :1810-1815, Early node ranges :1818-1822) → free_area_init_node
  (:1656-1688: get_pfn_range_for_nid :1638-1654, Initmem print
  :1671-1673, calculate_node_totalpages :1277-1318) → sparse_init
  (sparse.c:320) → memmap_init (:940-977) → memmap_init_zone_range
  (:915-937) → init_unavailable_range (:820-836, print :834-835 gated
  pgcnt≠0).
- **KEY INSIGHT — the m4096 trap**: init_unavailable_range counts via
  `for_each_valid_pfn` (mmzone.h:2340-2343) = SECTION-granular validity
  (present ⟺ intersects memblock.memory — memblocks_present sparse.c:199-
  215; all present sections EARLY post-sparse_init — sparse.c:249-256/:282-
  318 → early_section short-circuit :2304). The m4096 hole [0x7ffdf,
  0x100000) counts only section-15's 33 pages; sections 16-31 (2G-4G PCI
  gap) skipped. My first reading (raw range length) predicted 524321 —
  the golden (33) falsified it; the section model reconciles ALL FOUR
  configs exactly, including hole ATTRIBUTION (trailing hole → DMA32 in
  m256/m512/m2048; → Normal in m4096 via region 3's pass).
- **Region nid resolved**: memblock_add passes MAX_NUMNODES (memblock.c:
  758); the NUMA flow reassigns node 0 — q35 no-SRAT → ACPI/AMD attempts
  fail → dummy_numa_init (numa.c:212-223, prints + memblk [0,
  PFN_PHYS(max_pfn))) → numa_register_meminfo memblock_set_node (numa_
  memblks.c:405-409; comment numa.c:138-139). Golden "node   0:" ×4.
- **ALL FOUR goldens fully hand-derived** (design §3.8 table): last_pfn
  values (m4096 TWO prints 0x180000 + 0x7ffdf), zone spans, Initmem,
  DMA 1 + DMA 97 + DMA32/Normal 33, NUMA fake-node lines — every line
  matched.
- **Decisions D6-D10**: D6 gating (ferrinux.meminfo) + payload positions
  (last_pfn before RAMDISK; NUMA lines after RAMDISK; zone cluster
  before Memory: — golden timestamp order); D7 NUMA fallback prints
  INCLUDED (deterministic, golden-confirmed) + NODE_DATA(0) allocated
  (mm/numa.c:25-26) recorded unmodeled (§3.4 allocation-address class);
  D8 zonelists cluster deferred (page_alloc.c:6020/:6201/:6206 —
  Phase 3.2 trigger; m4096 Policy-zone difference noted); D9 recorded
  unmodeled list (struct-page writes, pr_debug totalpages, hugetlb/kho,
  memoryless branch modeled anyway, Movable per-node lines, no-print
  helpers); D10 MAX_ARCH_PFN = 0x400000000 hardware-derived (non-L5,
  golden ×4).
- **Not claimed**: nothing implemented yet — M-B.9b (payload + boots)
  and M-B.9c (C-oracle) pending; universal equivalence (finite tests).

### 2026-12-17 — M-B.9b: zone/memmap emission unit — payload + boot verification

Design §3.8 implemented + verified. Commit: M-B.9b.

- **Payload** (main.rs): `mb9_end_ram_pfn` (e820.c:860-894 walk — RAM/ACPI
  filter, limit-clamp+break, MAX_ARCH_PFN clamp) + `mb9_print_last_pfn`
  (e820.c:891-892); `mb9_numa_fallback_prints` (numa.c:214-217 — the two
  dummy_numa_init prints); `mb9_zone_cluster` (span loop init.c:999-1011 +
  mm_init.c:1768-1787; Zone ranges/Movable/Early-ranges prints;
  get_pfn_range_for_nid + Initmem/memoryless; calculate_node_totalpages
  spans/absent/present; memmap walk with persistent hole_pfn + trailing
  round_up; `mb9_valid_pfn_count` = the for_each_valid_pfn section model —
  present ⟺ intersects memblock.memory, highest-present cap, early
  short-circuit); `mb9_emit_unavailable` (pgcnt≠0 gate). New ConsoleOut
  formatters: hash018llx (%#018Lx), hashlx (%#lx), str_pad8 (%-8s); %3d
  reuses dec_width. Positions (D6): last_pfn prints after trim_bios_range
  before ingestion (setup.c :1031→:1046→:1070); NUMA + zone cluster after
  the RAMDISK block, before Memory: (initmem_init :1203 > reserve_initrd
  :1185; mm_core_init_early in start_kernel).
- **New tool** `tools/tests/check_zonemap.py`: pattern-group extractor
  (last_pfn sequence / NUMA pair / contiguous zone-cluster block with
  shape regexes) + byte-exact sequence comparison, timestamp-stripped.
  Two bring-up bugs caught by the first run (text-mode read; TS-strip
  `\s*` eating the zone lines' leading indentation — fixed to strip
  exactly the one separator space).
- **Boot matrix** (image 031ca6a2…b1017, verification build, no record):
  8/8 RAN-TO-END. reg ×4 (2048/256/512/4096): compare_boot.py strict
  DIFF-PASS + direct grep 0 emission lines (gate intact). flag ×4:
  check_zonemap.py DIFF-PASS ×4 — m2048 zone block 12 lines byte-exact;
  m4096 13 lines (3 node ranges; **Normal:33 attribution reproduces** —
  the section-validity trap; two last_pfn prints 0x180000/0x7ffdf);
  check_meminfo.py DIFF-PASS ×4 (RAMDISK + totals 261620K/523764K/
  2096628K/4193780K + invariants).
- **Memory: figures**: reserved 152K→164K, code 27K→39K — PURELY image
  growth (+~12K zone code, §3.4 class). Totals/RAMDISK/format unchanged.
- **Evidence**: 12 comparison reports + README in
  `docs/evidence/mb9-zone-memmap-20261217/`; captures copied to
  `tests/golden/ferrinux-mb9-*`.
- **Not claimed**: zonelists cluster (D8 deferred); NODE_DATA print
  (D7); struct-page writes (D9); synthetic topologies (M-B.9c oracle
  leg); universal equivalence (finite tests).

### 2026-12-17 — M-B.9c: zone/memmap C-oracle differential (Phase 3.1 close)

Design §3.8 oracle leg + Rust mirror. Commit: M-B.9c.

- **Oracle** `tools/oracle/zone-memmap/`: `generate_oracle.py` extracts
  **22 frozen fragments** from the immutable tree (mmzone.h inlines
  populated_zone/valid_section/early_section/first_valid_pfn/
  next_valid_pfn/zone_to_nid; memblock __next_mem_pfn_range/
  memblock_start_of_DRAM/memblock_get_region_node; init.c
  arch_zone_limits_init; e820.c e820__end_ram_pfn + 2 wrappers; mm_init.c
  __absent_pages_in_range/zone_absent+spanned_pages_in_node/
  adjust_zone_range_for_zone_movable/calculate_node_totalpages/
  get_pfn_range_for_nid/init_unavailable_range/memmap_init_zone_range/
  memmap_init) with per-fragment sha256 provenance (`out/provenance.json`)
  + a generator-time assertion that every fragment's IS_ENABLED(...) use
  is CONFIG_SPARSEMEM_VMEMMAP (the harness IS_ENABLED=1 simplification
  validity). The free_area_init span loop + prints (:1768-1822) and the
  Initmem block (:1665-1677) are harness copies of frozen TEXT (full
  functions drag in the node machinery).
- **Corpus** (10 scenarios, `scenarios.txt`; grammar + derivations
  pinned): S1-S4 the four boot-evidence configs (M-B.9b zonemap
  cross-validation at oracle level; m4096 = the attribution trap:
  Normal:33, two P records, DMA32 absent 0x80021) + six edges (mid-holes
  at 3 scales; section-aligned end; above-4G-only P2 ZERO edge "0x0" +
  count-0 hole (no L); ACPI walk inclusion; e820.c:880-883
  limit-clamp+break; DMA/DMA32 boundary-crossing hole). Semantic dump
  records S/P/L/N/Z — numeric P avoids the glibc zero-divergence domain
  (kernel emits %#lx prefix UNCONDITIONALLY — M-B.5a finding; S7
  exercises the zero edge).
- **Rust mirror** `rust/memblock/tests/zone_memmap_oracle_dump.rs`:
  same frozen flow, payload's ConsoleOut formatters mirrored
  (hash018llx/hashlx/str_pad8/dec_width); corpus E lines = POST-trim
  e820 state (baseline prints PRE-trim — trim_bios_range setup.c:1031
  precedes the :1046 walk); R lines = final post-ingest memory (nid 0,
  D7). Mirror-vs-payload layering residual recorded (initrd-oracle
  precedent; payload pinned by M-B.9b boot evidence).
- **Result**: run.sh first full pipeline run **DIFF-PASS 198 dump lines,
  10/10 scenarios** (two Rust-side format bugs — missing "L "-prefix
  separator spaces — caught during bring-up, before the first diff).
  First-pass arithmetic slips in the S1/S2/S3/S4/S8 hand pins (DMA-zone
  region-2 overlap absent 0x61/present 0xf9e — NOT 0xf61/0x9e; S8 node
  start pfn 0x100, not 1) caught by the oracle cross-check — the frozen
  fragments are the authority; derivations corrected in scenarios.txt
  with slip record (reservation-flows precedent).
- **Sanity boots** (citation-fix rebuild, image c5a96425…01cbf;
  main.rs change comment-only): ferrinux-mb9c-reg strict DIFF-PASS +
  0 emission lines (gate intact); ferrinux-mb9c-flag-2048 meminfo +
  zonemap DIFF-PASS. Workspace suite 14 ok / 0 failures.
- **Citation-accuracy pass** (frozen tree authority): init_unavailable_range
  = mm_init.c:820-836 (design §3.8, PROGRESS, main.rs comment); struct-page
  writes :828-829; counter :827-833; first_valid_pfn mmzone.h:2295-2317.
- **Evidence**: `docs/evidence/mb9-zone-memmap-20261217/` (oracle-run.log,
  oracle-dump.txt, rust-dump.txt, provenance.json + README addendum);
  oracle README at `tools/oracle/zone-memmap/README.md`.
- **Not claimed**: zonelists cluster (D8 deferred); struct-page writes
  (D9); synthetic topologies beyond the corpus (multi-node SRAT layouts,
  memoryless nodes; kernelcore/movablecore — D9); universal equivalence
  (finite differential evidence).

### 2026-12-17 — M-B.10a: zonelist emission unit — design analysis (design §3.9)

Phase 3.2 first unit (D8 trigger: the zonelists cluster). Design note
only; implementation M-B.10b, oracle M-B.10c pending.

- **Golden window** (×4 configs, CRLF + timestamp prefix): Fallback
  order (`Fallback order for Node 0: 0 ` — trailing space byte-verified)
  / Built 1 zonelists, mobility grouping on.  Total pages: N / Policy
  zone: DMA32|Normal / mem auto-init (report_meminit, adjacent). N =
  65405 (m256) / 130941 (m512) / 524157 (m2048) / 1048445 (m4096).
- **Key derivations** (frozen cites, design §3.9): vm_total_pages =
  nr_free_zone_pages(gfp_zone(GFP_HIGHUSER_MOVABLE) = ZONE_MOVABLE = 3
  — gfp.h:106-116 table 0xa) = Σ (managed − high_wmark) over ALL
  populated zones = **Σ present_pages**: managed = present at
  free_area_init (mm_init.c:1551/:1348; DEFERRED_STRUCT_PAGE_INIT off;
  memblock_free_all later) and high_wmark = 0 at zonelist-build time
  (pgdat double-zeroed — mm/numa.c:31 memset + memblock.c:1846 zeroing
  contract; __setup_per_zone_wmarks page_alloc.c:6711-6772 only runs via
  init_per_zone_wmark_min = postcore_initcall :6838-6855, AFTER
  mm_core_init). node_order = [0] for ANY single-node config
  (find_next_best_node first-if path :5917-5921). Mobility gate =
  pageblock_nr_pages (1<<9: HUGETLB_PAGE_ORDER 9 vs PAGE_BLOCK_MAX_ORDER
  10) × MIGRATE_TYPES 4 (CMA + MEMORY_ISOLATION not set) = 2048 — all
  configs ≥ 65405 → "on". policy_zone via build_zonerefs_node's
  check_highest_zone (:5850, k != ZONE_MOVABLE guard): highest populated
  non-Movable zone. mem auto-init strings = config constants
  (INIT_STACK_ALL_ZERO=y; INIT_ON_*_DEFAULT_ON unset). mminit_verify_
  zonelist silent (mminit_loglevel 0 < MMINIT_VERIFY 1; golden 0 hits).
- **Cross-validation**: all four golden Total-pages values reproduce
  EXACTLY from the M-B.9c corpus Z records (3998+61407; 3998+126943;
  3998+520159; 3998+520159+524288) — the §3.8 spanned/absent/present
  model is the single source.
- **Decisions**: D11 scope = the four window prints (mm_core_init
  remainder recorded with triggers); D12 gating = ferrinux.meminfo (D6
  precedent); D13 positions = after the zone cluster, before Memory:
  (golden order); D14 oracle plan (reuse S1-S4 + S7 + new edges: tiny
  memory mobility-off, ==2048 boundary, synthetic Movable-populated
  guard); D15 recorded unmodeled (NODE_DATA print D7 class, hotplug
  path, boot-param domains, zoneref contents).
- **Not claimed**: nothing implemented yet — M-B.10b/M-B.10c pending;
  universal equivalence (finite tests).

### 2026-12-17 — M-B.10b: zonelist window — payload + boot verification

Design §3.9 implemented + verified. Commit: M-B.10b.

- **Payload** (main.rs): `mb10_zonelist_cluster` — the four
  mm_core_init-window prints: Fallback order (page_alloc.c:6020-6023;
  node_order = [0] single-node invariant via the find_next_best_node
  first-if path :5917-5921; the trailing space is real — byte-verified
  golden), Built zonelists (:6201-6203; nr_online_nodes = 1,
  str_off_on(0) = "on", TWO spaces after the period), Policy zone
  (:6205-6206; build_zonerefs_node's descending check_highest_zone walk
  :5839-5855 + mempolicy.h:153-158 guard), mem auto-init (report_meminit
  mm_init.c:2543-2546; config constants — INIT_STACK_ALL_ZERO=y,
  INIT_ON_*_DEFAULT_ON unset). vm_total_pages = Σ zone_present over
  populated zones (managed = present at free_area_init; high_wmark = 0 —
  pgdat double-zeroed + postcore_initcall timing; gfp_zone offset
  ZONE_MOVABLE = 3 covers all). Mobility gate = 512 × 4 = 2048
  (pageblock-flags.h:60 + mmzone.h:118-143 config facts).
- **Refactor**: `Mb9ZoneModel` struct + `mb9_zone_model` constructor
  (span loop + get_pfn_range_for_nid + calculate_node_totalpages,
  zone_present RETAINED) — the §3.8 model is the SINGLE SOURCE for
  mb9_zone_cluster (emission/walk, via bindings keeping the body
  textually identical) and mb10_zonelist_cluster (design §3.9). The
  boot matrix is the regression gate.
- **Tool**: check_zonemap.py extended with group [4] — the zonelist
  window (4 shape regexes; the Fallback trailing space + the Built
  double-space encoded; scattered-line extraction, ordered comparison;
  emission-absent sanity extended). Verified ×4 goldens (4 lines each)
  + golden self-comparison.
- **Boot matrix** (image ab409fed…e141c, verification build, no
  record): 8/8 RAN-TO-END. reg ×4: compare_boot.py strict DIFF-PASS +
  direct grep 0 emission lines (zonelist + M-B.9 patterns — gate intact
  through the refactor). flag ×4: check_zonemap.py FOUR-group DIFF-PASS
  (the [4] window byte-exact: Total pages 524157/65405/130941/1048445 =
  the §3.9 Σ present derivation EXACT; == the golden Memory: totals ×4
  via check_meminfo [3]/[4] cross-validation; m4096 Policy zone: Normal
  reproduces the attribution-trap config) + check_meminfo.py hard
  checks DIFF-PASS ×4.
- **Memory: figures**: code 39K→43K, reserved 164K→168K — PURELY image
  growth (mb10 code; §3.4 class). Totals/RAMDISK/format/invariants
  unchanged.
- **Citation-accuracy pass**: report_meminit pr_info = mm_init.c:2543-
  2546 (first) / :2547 (second, gated off) — fixed in main.rs comment +
  design §3.9 + tool docstring during bring-up.
- **Evidence**: 12 comparison reports + README in
  `docs/evidence/mb10-zonelist-20261217/`; captures copied to
  `tests/golden/ferrinux-mb10-*`. Workspace suite 14 ok / 0 failures.
- **Not claimed**: the zonelists cluster beyond the window prints (D15);
  multi-node/SRAT topologies (D15); boot-param domains (D15); M-B.10c
  C-oracle leg; universal equivalence (finite tests).

### 2026-12-17 — M-B.10c: zonelist window C-oracle differential

Design §3.9 D14 oracle leg + corpus extension. Commit: M-B.10c.

- **Oracle** (`tools/oracle/zone-memmap/`): 12 new frozen fragments —
  mmzone.c zone_in_nodemask + __next_zones_zonelist; gfp.h gfp_zone;
  page_alloc.c zoneref_set_zone/build_zonerefs_node/build_zonelists_in_
  node_order/build_thisnode_zonelists/find_next_best_node/build_zonelist
  s (occurrence 0 = CONFIG_NUMA=y)/nr_free_zone_pages; mempolicy.h
  check_highest_zone; string_choices.h str_on_off (34 total). Generator
  assertion: the GFP_ZONE_TABLE 0xa entry == ZONE_MOVABLE against the
  frozen text (the gfp_zone offset the window derivation depends on).
  Harness environment (all cited): gfp chain (gfp_types.h enum +
  defines + GFP_USER chain; KASAN unset → SKIP_KASAN = 0), zoneref/
  zonelist/ZONELIST_*, single-node nodemask simplifications (set-bit
  for_each_node_mask), node_load/node_distance stubs, cpumask stubs
  (penalty loop unreachable single-node), managed_pages/_watermark/
  watermark_boost zone fields (set-at-totalpages timing: free_area_init_
  core :1551 after calculate_node_totalpages :1675), CONFIG_NUMA=1.
  The window harness transcribes build_all_zonelists (:6177-6208) +
  the __build_all_zonelists node loop (:6110-6125) + report_meminit
  (:2532-2548 config constants); the Fallback print lives in the
  FROZEN build_zonelists fragment (pr_info/pr_cont capture).
- **Corpus 10 → 12**: S11 edge-tiny-mem-mobility-off (256 pages — the
  :6196-6199 TRUE branch "off" + the first DMA-policy scenario); S12
  edge-boundary-2048 (vm_total EXACTLY 2048 — the STRICT `<` boundary
  "on"). G records (D14c): check_highest_zone invoked DIRECTLY on each
  scenario's final policy_zone — the Movable-populated SCENARIO was
  REJECTED (injecting Movable presence corrupts the zone-memmap dump
  half: the memmap walk's zone_id persistence + trailing attribution
  would change — D9 kernelcore domain); the guard is exercised at
  fragment level with per-scenario differentiation (G 3 1 ×7 / G 3 2 ×3
  / G 3 0 ×2). Deviation recorded in design §3.9 D14.
- **Result**: run.sh **DIFF-PASS 318 dump lines, 12/12 scenarios** —
  the four golden-config windows reproduce the M-B.10b boot evidence
  EXACTLY at oracle level (Total pages 524157/65405/130941/1048445 +
  Policy DMA32×3/Normal; S7 Normal-only 524288; S11 off-branch 256;
  S12 boundary-on 2048). Workspace suite 14 ok / 0 failures.
- **Corpus-comment corrections** (the frozen fragments are the
  authority — the reservation-flows precedent): the S11/S12 G
  derivations initially wrote "G 1 2" (ZONE_DMA is 0, not 1 — the
  oracle's own G records caught it); the S1 derivation typo 0x7eddf →
  0x7efdf (0x7FFDF − 0x1000; the dump values were always correct —
  520159).
- **Evidence**: `docs/evidence/mb10-zonelist-20261217/` (oracle-run.
  log, oracle-dump.txt, rust-dump.txt, provenance.json 34 fragments +
  README addendum); tool README updated (fragment list + corpus table +
  G semantics + result).
- **Not claimed**: the zonelists CLUSTER beyond the window prints (D15);
  multi-node/SRAT topologies (D15); boot-param domains (D15); universal
  equivalence (finite differential evidence).

### 2026-12-17 — M-B.11a: buddy allocator unit — design analysis (design §3.10)

PLAN §4 item 1 remainder (boot/memory-map → buddy → page tables/VM).
Design note only at the time; M-B.11b DONE (see the M-B.11b section
below); M-B.11c/d pending. The working skeleton
(`docs/design/buddy-skeleton-notes.md`) is SUPERSEDED by §3.10 (kept as
the record; its Dentry/Inode-cache claim corrected — D18).

- **Boot free path — mapped end-to-end** (line-verified cites in §3.10):
  memblock_free_all (free_unused_memmap NO-OP via the VMEMMAP early
  return; reset_all_zones_managed_pages — managed = 0 AFTER the zonelist
  window, so the §3.9 step-3 model stands; the restore is per-freed-range
  in __free_pages_core-early) → free_low_memory_core_early
  (for_each_free_mem_range over the non-reserved memory) →
  __free_memory_core (PFN_UP/DOWN + the LIVE HIGHMEM-unset max_low_pfn
  clamp) → __free_pages_memory (chunk decomposition: order = min(10,
  __ffs(start)), start==0 → 10; shrink loop) → memblock_free_pages
  (DEFERRED dead; kmsan stub true) → __free_pages_core(MEMINIT_EARLY)
  (per-page __ClearPageReserved + refcount 0; managed += nr_pages) →
  __free_pages_ok(FPI_TO_TAIL) → __free_pages_prepare (boot-fresh pages
  pass — all bad-state branches cold; check_pages key off) →
  free_one_page (lock branch; llist drain empty) → split_large_buddy
  (order > pageblock_order 9 → cap 9; per-pageblock mt) →
  __free_one_page (the insert+coalesce core: merge loop while order <
  10; find_buddy_page_pfn; the >= 9 mergeable guard; page_is_guard
  false; change_pageblock_range never fires [MECHANISM CORRECTED at
  M-B.11b — NOT "all boot pageblocks UNMOVABLE": the memmap walk makes
  the memory∩zone pageblocks MOVABLE; the never-fires conclusion holds
  via the buddy-pair argument — see the M-B.11b section + design §3.10
  refinement]; combined_pfn = buddy_pfn & pfn; FPI_TO_TAIL → tail
  insert; shuffle off). Initial state: zone_init_free_lists +
  zone->initialized + per-section pageblock flags (SPARSEMEM) +
  MIGRATE_UNMOVABLE default.
- **Allocation path — core mapped**: entry (__alloc_frozen_pages_noprof
  — ac build + fastpath flags + slowpath dispatch; __gfp_pfmemalloc_
  flags → 0 at boot) → get_page_from_freelist (zonelist walk; cpusets
  key DISABLED at boot; skip_kswapd_nodes false (single node);
  watermarks — **mark 0 + lowmem_reserve 0 at boot** (the postcore
  init_per_zone_wmark_min timing fact again) → every check passes) →
  rmqueue (pcp for order ≤ 3; **pcp = batch-1 pass-through** —
  BOOT_PAGESET_HIGH 0 / BATCH 1 → nr_pcp_alloc returns 1) →
  rmqueue_buddy (HIGHATOMIC/OOM branches cold at boot) → __rmqueue
  (smallest-fit → claim → steal; CMA dead) + find_suitable_fallback
  (the fallbacks table :1953-1957) + should_try_claim_block (order ≥ 4
  or UNMOVABLE/RECLAIMABLE → true; mobility-grouping false → MOVABLE
  small orders steal-only) + expand (head-insert halves) +
  page_del_and_expand. Slowpath reclaim/OOM/compaction subsystems
  recorded out-of-slice (D20).
- **Config facts verified**: COMPACTION=y (capture inactive at boot —
  verify-list); MEMCG/MEMORY_HOTPLUG/PAGE_REPORTING/DEBUG_PAGEALLOC/
  SHUFFLE_PAGE_ALLOCATOR/CMA/THP/MEMORY_ISOLATION/UNACCEPTED_MEMORY
  unset; CPUSETS=y + CPUSETS_V1 unset; MAX_PAGE_ORDER 10; NR_PAGE_ORDERS
  11; PAGE_ALLOC_COSTLY_ORDER 3; the M-B.11b verify-list recorded in
  §3.10.
- **D18 correction** (the skeleton's claim falsified): the Dentry/
  Inode-cache prints come from alloc_large_system_hash HASH_EARLY →
  **memblock_alloc** (mm_init.c:2372-2377) — NOT buddy/alloc_pages_exact
  (that branch serves non-EARLY hashes). They belong to the future
  vfs-caches slice unit and sit BEFORE the zonelist window in the
  golden (:63086/:63349 < :67736) — the D13 window shifts accordingly.
- **Decisions**: D16 payload scope + the OPEN page-state representation
  decision (per-pfn packed table vs interval/free-block model — decide
  at M-B.11b; constraint: the oracle leg may use per-page state freely,
  the payload runs in slice RAM); D17 verifiability (no direct golden
  print — oracle-level differential + consumer-unit boot DIFF-PASSes);
  D19 pcp pass-through; D20 recorded unmodeled (slowpath subsystems +
  the config-dead branches + the verify-list items).
- **Not claimed** (at M-B.11a time): nothing implemented yet; universal
  equivalence (finite tests). M-B.11b has since landed (below).

### 2026-12-17 — M-B.11b: buddy boot free path — crate + C-oracle + payload integration + boot verification

PLAN §4 item 1 remainder. D16 RESOLVED + the boot free path implemented
(rust/buddy) + C-oracle differential (tools/oracle/buddy-free) + payload
integration (mb11_buddy_free_path) + boot matrix 8/8. Evidence
`docs/evidence/mb11-buddy-free-20261217/`.

- **D16 RESOLVED (the representation)**: per-(zone, order, mt) block
  COUNTS + conservation invariants (fail-loud) + the per-range
  TRANSIENT POSITIONAL INDEX (RANGE_INDEX_CAP 2048; per-range peak =
  range_pages/1024 + O(1) — the merge pattern: each o10 chunk
  contributes ONE permanent o10 block, the intermediate o9 piece is
  transient). The full block lists live oracle-side (the per-page
  frozen structures) + mirror-side via the `ListSink` event trait
  (payload: NoopSink — counts + conservation only; mirror test: the
  Vec-tracking sink — the dump's list order). Single transcription of
  the merge core. The cross-range buddy soundness PROVEN (the per-range
  index is sufficient): a buddy pair straddling a free-range boundary
  can never match a previous-range head — the head-block-containment
  argument (the head's block ⊆ the previous range → the buddy ≤ E_prev
  → the pfn = buddy ^ 2^o ≤ E_prev < S_cur — contradiction); recorded
  in tools/oracle/buddy-free/README.md.
- **The pageblock mt story RESOLVED** (corrects the §3.10 mechanism —
  the conclusion stands): the usemaps are zeroed by sparse_usage_init
  (initial 0 = UNMOVABLE); the memmap walk (mm_core_init_early, BEFORE
  build_all_zonelists — init/main.c:1023 < :1062) writes
  MIGRATE_MOVABLE at pageblock-aligned pfns in zone∩memory ranges (the
  mobility flag is 0 then); build_all_zonelists then sets the flag
  (vm_total = Σ present < 2048 → 1; the golden "grouping on" confirms
  real sizes ≥ threshold). A freed o9-aligned piece's pageblock is
  ALWAYS MOVABLE → the order ≥ 9 mismatch guard never blocks at boot →
  change_pageblock_range never fires (the buddy-pair argument — README;
  modeled for fidelity regardless).
- **C-oracle** tools/oracle/buddy-free: 54 frozen fragments (sha256
  provenance + the IS_ENABLED=1 pin set {SPARSEMEM_VMEMMAP,
  HAVE_ARCH_PFN_VALID=0, MEMORY_HOTPLUG=0, HIGHMEM=0,
  DEFERRED_STRUCT_PAGE_INIT} asserted against the reference .config) +
  the harness zone model = the NODE-CLAMPED span transcription
  (calculate_node_totalpages mm_init.c:1277-1318 — the corpus-equivalent
  refactor verified against the raw-span dump) + the conservation
  invariants (Σ listed == Σ managed == Σ vmstat NR_FREE_PAGES == T —
  loud abort). The 8-scenario corpus (B1-B8) hand-derived FIRST; the
  B4 (T=2048 not 3072) + B8 (range-2 = two o9 chunks, buddies = hole
  0x1400/tail 0x1a00, NO merge — the XOR slip) first-pass corrections
  recorded (the M-B.9c precedent). **DIFF-PASS 558 dump lines, 8/8
  scenarios** (B/Z/U/F/T records; the U map = the pageblock mt over
  [0, round_up(max_pfn, PAGES_PER_SECTION))).
- **Rust crate rust/buddy**: FreeRangeWalk (__next_mem_range lockstep
  — memblock.c:1274-1346); zone_spans (the arch_zone_limits_init + span
  loop + get_pfn_range_for_nid + zone_spanned_pages_in_node +
  calculate_node_totalpages transcription — serves the mirror; the
  payload passes its boot-verified Mb9ZoneModel spans — the single
  source, design §3.9 — the layering residual recorded, initrd-oracle
  precedent); the frozen free chain (__free_memory_core →
  __free_pages_memory → memblock_free_pages → __free_pages_core →
  __free_pages_ok → free_one_page → split_large_buddy → __free_one_page
  merge loop) + the pageblock mt machinery + the mobility gate. 8
  hand-derived unit pins (buddy_free_tests — counts/managed/total/
  mobility + the list contents in LIST ORDER) + the corpus dump mirror
  (buddy_free_oracle_dump). The crate API keeps the payload's boot stack
  small: run() materializes the ~1.5 KB result (the TEST path — host
  stack); boot_free_path_check → run_inner → Result<(), _> (the payload
  path — the result stays in the model fields).
- **Bring-up defect caught by the differential + fixed**: the merge
  loop deleted the buddy from the index + the sink but never
  decremented the per-(zone, order, mt) count (B2: observed 3072 !=
  total 2048 — the baseline __del_page_from_free_list page_alloc.c:857-
  877 does list_del + area->nr_free--). Fixed (the count decrements
  with the sink's deleted event, targeting the insertion-time mt). The
  conservation fail-loud earned its place (the M-B.9c "first-pass slips
  are caught" precedent — in BOTH directions).
- **Payload integration**: mb11_buddy_free_path (kernel-x86-64/src/
  main.rs — after mb10_zonelist_cluster, before the Memory: block; the
  baseline position mm_core_init build_all_zonelists → memblock_free_all
  → mem_init); MB11_BUDDY_MODEL static (~37 KB .bss — the boot stack
  ruled out stack locals; the MB5C precedent); NoopSink; SILENT on
  success (D17 — no direct golden print until the consumer units);
  panic_model_buddy_free_fail fail-loud sentinel (the ramdisk-sentinel
  pattern). PLACEMENT NOTE: the call sits inside the flag-gated
  mb5c_memory_accounting (the memory model is built there); the
  baseline's memblock_free_all is UNCONDITIONAL — the unconditional
  placement (splitting the model construction from the gated prints) is
  deferred to M-B.11c/d (when the buddy state feeds the Memory: figures
  the ordering becomes load-bearing). The flag ×4 matrix is the M-B.11b
  boot evidence; the reg ×4 confirm the protocol window untouched.
- **BOOT STACK FINDING (pre-existing defect, fixed here)**: the
  payload's boot stack was 4 KiB — a DEVIATION from the baseline
  (BOOT_STACK_SIZE = 0x4000 = 16 KiB — boot.h:36-37 CONFIG_X86_64;
  head_64.S:527-530 — the SAME stack startup_32 :119 + startup_64 :338
  run on; boot.h:74's 0x1000 is the !X86_64 branch) AND chronically
  over-committed: measured frame arithmetic rust_main 2112 B + mb5c
  2312 B = 4424 B PRE-M-B.11b (the excess wrote into the .bss tail
  below boot_stack — latent-benign by layout luck; M-B.5c..M-B.10
  boots passed regardless). The M-B.11b buddy inlining added ~80 B
  (mb5c frame 0x8c8 → 0x918; peak 4496 B). FIX: boot_stack 4096 →
  0x4000 (baseline-faithful); peak 4496 B << 16384 B (3.5 KiB
  headroom). The decompress-boot stub's separate 4 KiB stub_boot_stack
  is M-B.6 territory (iterative decompression — no deep frames;
  recorded, not changed).
- **Boot matrix 8/8 RAN-TO-END**: reg ×4 strict DIFF-PASS (conditions
  7/7, e820 + gaps + protocol byte-exact) + flag ×4 meminfo + zonemap
  DIFF-PASS. The model's conservation passes on ALL FOUR real geometries
  (0 FERRINUX-PANIC-MODEL markers — the flag boots execute it). Capacity
  facts: m4096 range-index peak ~769 (the below-4G free range ~3 GB /
  1024 pages per o10 chunk) < RANGE_INDEX_CAP 2048 (margin 2.7×); the
  pageblock map 2560 (0x140000 >> 9) < PAGEBLOCK_MAP_CAP 4096. The
  design §3.10 D16 quote "m4096 peak ~258" is the ABOVE-4G figure — the
  true max is the below-4G ~769 (recorded; both within the cap). Memory:
  figures moved only via image growth (bss 71K→83K = +12K stack + model
  .bss; reserved → 220K — the §3.4 image-specific class — reported-not-
  required; the hard checks [1]-[4] pass: RAMDISK byte-exact, format,
  TOTAL K = the e820-derived physpages both sides).
- **Not claimed**: universal equivalence (finite tests — the corpus +
  the 4 geometries); the allocation core (M-B.11c), the consumer units
  (M-B.11d), the slowpath subsystems (D20 recorded out-of-slice) are
  pending; the payload placement is flag-gated (the placement note
  above).

### 2026-12-17 — M-B.11c: buddy allocation core — Rust model + C-oracle differential

PLAN §4 item 1 remainder. The D21/D22 design (§3.10 refinements)
implemented: the Rust allocation core (rust/buddy/src/alloc.rs —
M-B.11c-b, 12 sub-pieces, 74 hand-derived pins) + the C-oracle leg
(tools/oracle/buddy-alloc/ — M-B.11c-c, 89 frozen fragments + the
12-scenario corpus, both D22 families). Evidence
`docs/evidence/mb11c-buddy-alloc-20261217/`.

- **M-B.11c-b the allocation core** (impl + test): the per-(zone,
  order, mt) BLOCK LISTS (D21 — ALLOC_LIST_CAP=64; head-first list
  order; expand adds the upper halves to the HEAD — :1754) + the
  frozen chain transcription in 12 sub-pieces: store + smallest/expand
  (1) / fallbacks+steal (2) / pageblock mt map (3a) / block-move (3b)
  / prep_move zone-straddle (3c) / claim dispatch FULL+PARTIAL (4 —
  the alike_pages signed i64 for the order-10 pageblock crossing; the
  boost_watermark/ALLOC_KSWAPD branch dead — watermarks 0) / __rmqueue
  dispatch (5a) / the buddy workers nr_pcp_alloc D19 + rmqueue_buddy +
  rmqueue_bulk (5b) / the pcp pass-through + rmqueue entry (5c) / the
  gfp decode (5d-i) / AllocContext (5d-ii) / get_page_from_freelist
  boot-reduced walk (5d-iii). 74 pins (buddy_alloc_tests); no_std;
  the model is library-side (the payload does NOT run allocation in
  M-B.11c — D21; the consumer units are M-B.11d).
- **M-B.11c-c the C-oracle leg** (diff-pass): tools/oracle/buddy-alloc/
  — generate_oracle.py imports the buddy-free generator (the 54-fragment
  free chain reused — the layout-back family) + the 35-fragment alloc
  chain (provenance.json sha256 per fragment; the IS_ENABLED set
  extended CONFIG_CMA/CONFIG_TRANSPARENT_HUGEPAGE pinned unset). The
  harness = the buddy-free copy + the ALLOC EXTENSION + the
  get_page_from_freelist boot-reduced walk copy (the watermark gate
  IMPLEMENTED with the frozen fragments; the observational-equivalence
  argument recorded inline). The 12-scenario corpus (A1-A9 synthetic +
  B-1..B-3 layout-back; ALL hand-derived FIRST — the derivations
  matched the oracle on the first run) — **DIFF-PASS 136 dump lines,
  12/12**; the per-alloc conservation (Σ listed + Σ allocated ==
  pre-total; Σ vmstat == Σ listed) after EVERY allocation (loud).
- **The movable_pages=0 corpus discipline** (recorded): no LRU/
  movable-ops pages in the M-B.11c-c corpus (the harness stubs false —
  the mirror's prep_move assumption); the partial-claim threshold with
  a nonzero movable count (the hardest fidelity point — §3.10
  :1529-1531) gets its corpus in M-B.11d (the page-state table).
- **The CLIPPY correction** (honest record): the earlier per-piece
  "clippy zero warnings" verifications were a GREP ARTIFACT (the
  clippy path line FOLLOWS the warning line). The real state had
  pre-existing buddy warnings (the doc continuations + the missing
  Default impls + the mirror loop indexing) — FIXED in the M-B.11c-c
  (c-2) commit (the dump bytes unchanged — re-verified DIFF-PASS; the
  buddy-free oracle regression re-verified 558 lines). The buddy
  package is now clippy + check --all-targets warning-free (the e820
  crate's pre-existing warnings are out of scope).
- **Not claimed**: universal equivalence (12 finite scenarios — the
  oracle cross-check is the authority for the covered branches; the
  M-B.11d page-state table + the payload integration are next).

### 2026-12-17 — M-B.11d-a: consumer-integration prep — design analysis

PLAN §4 item 1 remainder (the buddy unit's close). The M-B.11d scope
resolution + the page-state design + the block-list OPEN POINT analysis
(design §3.10 M-B.11d refinement). NO implementation (the design-note
unit — the M-B.11a/M-B.11c-a pattern).

- **Scope resolved**: M-B.11d = the consumer-integration PREP LAYER
  (the page-state table + the representation/reconciliation analysis +
  the integration path). The slab/vfs-caches consumer units (the
  ACTUAL consumption — the __alloc_pages fastpath :5490-5535 + the
  runtime free path) are LATER units; M-B.11d does NOT run real
  consumers in the payload (D21).
- **Page state (source facts)**: prep_move's movable count =
  `PageLRU || page_has_movable_ops` (:2048). page_has_movable_ops =
  PageMovableOps && (PageOffline || PageZsmalloc) (page-flags.h:1122-
  1126) — ZSMALLOC/MEMORY_HOTPLUG unset + the setters are zsmalloc/
  balloon only → ALWAYS FALSE in the slice. The only nonzero-movable
  path: PageLRU (PG_lru — folio_add_lru → lru_add — mm/folio.c:494 —
  the page-cache path). At boot no LRU pages → movable=0 CORRECT at
  boot (the M-B.11c-c discipline holds for boot); the consumer era is
  where it goes nonzero (the partial-claim threshold's hardest
  fidelity point — :1529-1531).
- **Page-state table design**: the per-PAGEBLOCK LRU counter
  (`pageblock_lru: [u16; PAGEBLOCK_MAP_CAP]` + count — the pageblock_mt
  pattern; m4096 max index 2560 < 4096; u16 ≤ 512/pageblock) + the
  mark/unmark API (the consumer-driven transitions; the LRU-page-not-
  free invariant) + prep_move reads the counter. The oracle corpus
  lifts the discipline (the X records + the nonzero-movable
  partial-claim scenarios).
- **The block-list OPEN POINT (D16 — analysis, decision deferred)**:
  the fixed ALLOC_LIST_CAP=64 (no_std — D21 assumed Vec but Vec needs
  alloc) overflows at the real geometries: the o10 list ~768 at m4096
  (3GB/4MB — coalescing can't pass MAX_PAGE_ORDER), ~512 at m2048.
  Unavoidable for the payload INTEGRATION path. Options: (a) raise CAP
  (≥1024 for o10; .bss 1408·CAP bytes — CAP 1024 ≈ 1.4 MB — changes
  the Memory: reserved figure, the §3.4 image-specific class); (b)
  heap-backed (no heap yet); (c) the interval/free-block model (the
  list-order semantics complicate it). DECISION DEFERRED to M-B.11d-d
  (the payload-integration sub-unit, with the RAM/observable analysis)
  — the library keeps the fixed CAP for the oracle/corpus. RECORDED.
- **D21 reconciliation**: the free-path model (counts + ListSink) =
  the BOOT-TIME PRODUCER; the allocation model (block lists) = the
  RUNTIME OWNER; the ListSink handoff seeds the lists (the layout-back
  corpus + the mirror — the oracle DIFF-PASS covers it). Post-boot the
  models don't share state.
- **Decomposition**: M-B.11d-a (this note) / M-B.11d-b (the page-state
  table — library + pins) / M-B.11d-c (the oracle corpus lifting the
  discipline — differential) / M-B.11d-d (the block-list representation
  decision + the payload integration path).

### 2026-12-17 — M-B.11d-b: page-state table — library + unit pins

PLAN §4 item 1 remainder (the buddy unit's M-B.11d decomposition,
item 2). The per-pageblock LRU counter (design §3.10 M-B.11d
refinement point 3) implemented in rust/buddy/src/alloc.rs + 12
hand-derived unit pins. LIBRARY-ONLY (the payload does not call the
new code — proven: the payload image is byte-identical except the
M-B.3 build-timestamp second).

- **The table**: `pageblock_lru: [u16; PAGEBLOCK_MAP_CAP]` +
  `pageblock_lru_count` (the pageblock_mt map pattern; indexed pfn >>
  PAGEBLOCK_ORDER; u16 — the legitimate maximum is pageblock_nr 512
  distinct pages per pageblock). The mark/unmark API:
  `mark_page_lru` / `unmark_page_lru` (the consumer-driven PageLRU
  transitions — the baseline setter folio_add_lru → lru_add →
  SetPageLRU, mm/folio.c:494-517, VM_BUG_ON_FOLIO(folio_test_lru)
  :498).
- **The fail-loud invariants** (AllocError +3 variants):
  `LruOnFreePage` — the LRU-page-not-free scan (pfn_in_free_block:
  the pfn covered by ANY (zone,order,mt) free block → mark/unmark
  fails; the baseline state machine never has a PageLRU page inside
  a buddy block); `LruNotMarked` — unmark of a zero-count pageblock;
  `LruCounterOverflow` — the 513th mark in a pageblock (pigeonhole:
  a duplicate — the VM_BUG_ON analogue). The counter-only table's
  blind spot (a duplicate mark BELOW the pageblock maximum is not
  detectable) is RECORDED in the doc comments — corpus discipline +
  the oracle differential backstop (the harness PageLRU is a per-pfn
  flag; an overcount diverges prep_move → dump mismatch).
- **prep_move's num_movable read side**: the recorded 0 assumption
  REPLACED — the count reads the pageblock counter (page_has_movable_
  ops is ALWAYS FALSE in the slice — ZSMALLOC/MEMORY_HOTPLUG unset +
  the setters are zsmalloc/balloon only, page-flags.h:1122-1126; the
  PageBuddy skip :2036-2041 never diverges from the counter because
  the mark-time invariant keeps marked pages outside free blocks).
  Boot-fresh → counters 0 → movable 0 (the M-B.11c-c corpus
  discipline's boot-time correctness — the existing pins unchanged).
- **The 12 pins** (buddy_alloc_tests — ALL hand-derived, matched the
  implementation on the FIRST run): the counter read side (3 marks →
  movable 3) / pageblock isolation / unmark decrements + zero-count
  fail-loud / mark-on-free-block (head + interior + the boundary
  pfn = block end OK) / unmark-unmarked / unmark-on-free-block (the
  clear-before-free ordering) / pageblock-full (512 marks + the 513th
  fail-loud) / map capacity (idx >= PAGEBLOCK_MAP_CAP) / the
  zone-agnostic scan / the THRESHOLD DIFFERENTIAL PAIRS — start
  MOVABLE (alike = movable; 255 marks → MET, 254 → None — the
  :2376-2377 boundary) + start UNMOVABLE/block MOVABLE (alike = 512
  - (free+movable); 256 → MET, 257 → None) / the claim-survives-
  counters pin (the expand cascade 255 + the counters untouched).
- **Verification**: cargo test -p buddy 96 (86 alloc + 2 dump + 8
  free); no_std build + check --all-targets + clippy buddy
  warning-free (e820's 11 pre-existing out of scope); the oracle
  regressions — buddy-alloc DIFF-PASS 136 lines + buddy-free DIFF-
  PASS 558 lines BOTH byte-identical (no X records in the corpus →
  no marks → the read side is behavior-neutral, as predicted); the
  payload zero-footprint proof (the stash/comparison builds:
  payload.bin byte-identical except the timestamp second — the nm-
  level comparison was blocked by a transient filesystem visibility
  glitch in the sandbox; the content-level comparison is stronger
  evidence anyway). The boot matrix does NOT re-run (the payload is
  unchanged — the M-B.11c-c library-only precedent).
- **NEXT**: M-B.11d-c — the oracle corpus lifting the discipline (the
  `X <pfn>` records + the harness PageLRU state + the nonzero-
  movable partial-claim scenarios hand-derived FIRST + the mirror
  support — the differential).

### 2026-12-17 — M-B.11d-c: the oracle corpus lifts the page-state discipline

PLAN §4 item 1 remainder (the M-B.11d decomposition, item 3). The X
records + the harness PageLRU real flag read + the nonzero-movable
partial-claim scenarios + the mirror support — the differential.
TOOLING-ONLY (tools/oracle/buddy-alloc + the mirror test — the buddy
library + the payload are UNCHANGED; zero footprint by construction).

- **The harness** (oracle_main.c): the PageLRU FALSE stub REPLACED
  with the real flag read (`flags.f & BIT(PG_lru)` — the PAGEFLAG
  pattern page-flags.h:552; page_has_movable_ops REMAINS false —
  ALWAYS false in the slice, cited). The `X <pfn> [<pfn>...]` record:
  the apply_x_marks application (the SetPageLRU side — folio_add_lru
  mm/folio.c:494-517; loud checks: within the modeled space / not
  Reserved / not PageBuddy (the LRU-page-not-free invariant) / not
  already PageLRU (the VM_BUG_ON_FOLIO analogue — the harness's per-pfn
  flag CAN detect the duplicate the model's counter-only table cannot;
  the asymmetry is recorded)). The STREAM ORDER: the X run attaches to
  the NEXT Q (the flat global pool + the per-request (off,cnt)
  attachment — the per-request arrays would be 64 MiB of BSS); the
  trailing run applies after the Q loop (the checks still run — no
  observable dump effect). No dump records for X (the effect is the Q
  outcomes).
- **The corpus** (scenarios.txt): the grammar header + the discipline
  note updated; 5 scenarios (A11-A15, hand-derived FIRST):
  A11/A12 the single-variable PAIR (identical U-o4-block state + M
  order-4 request; A11: 240 LRU marks → alike = 240 → 32+240 = 272 >=
  256 MET → the claim MOVES both blocks (the post M o4 = [16], mt 1);
  A12 control: 32 < 256 → the STEAL takes only the head (the post U
  o4 = [16], mt 0) — the divergence is the F record's mt field);
  A13 the CONSUMER-FLOW shape (Q1 steal → X marks the just-allocated
  page + 240 fiat → Q2's claim MET (32+241 = 273) → the post M o4 =
  [32]); A14/A15 the U-start/M-block direction PAIR (257 marks →
  alike = 512-261 = 251 → 255 < 256 → the steal's expand halves on
  the M lists (mt 1); control: alike 508 → 512 >= 256 → the claim
  moves to U (the halves on the U lists, mt 0)).
- **The mirror** (buddy_alloc_oracle_dump.rs): the X parse (the
  pending run → the request's pre_marks; the trailing → post_marks —
  the harness is authoritative for the stream semantics) + the
  run_scenario application (model.mark_page_lru fail-loud) + the pins
  (the count 12 → 17; the A11-A15 anchors on the diverging F records).
- **The verification**: DIFF-PASS **176 dump lines, 17/17 scenarios**
  (the frozen prep_move's PageLRU count == the model's per-pageblock
  counter; the X stream semantics identical both sides); the FIRST 136
  lines IDENTICAL to the M-B.11c-c evidence (the 12 pre-existing
  scenarios behavior-neutral under the real read — fresh pages
  flags.f = 0, as predicted); the buddy-free regression 558 lines
  DIFF-PASS; cargo test -p buddy 96; no_std build + check --all-targets
  + clippy buddy warning-free.
- **The two first-pass derivation slips** (honest record — the M-B.9c/
  B4-B8 precedent: the mirror pins caught them; the frozen source
  corrected them): (1) the MT ENCODING (MIGRATE_UNMOVABLE=0 /
  MIGRATE_MOVABLE=1 / MIGRATE_RECLAIMABLE=2 — the I records carried
  mt 1 for "U blocks" (actually M → the M request hit smallest
  directly, the claim never ran) + the pins' F-record mt fields);
  (2) the EXPAND FORM (the frozen `page[size]` offset form :1737-1757
  — page is the FIXED block head; each iteration adds page[size] at
  the decremented order → o2@100 → o1@102 + o0@101 — NOT the
  advancing-pointer form o0@103 I derived from memory; A1's existing
  pin corroborated the real form). The model + the harness were RIGHT
  both times (the A1 pins + the DIFF-PASS history); only the new
  hand-derivations slipped — the pins-then-oracle pattern did its job.
- **Not claimed**: universal equivalence (17 finite scenarios — the
  oracle cross-check is the authority for the covered branches; the
  layout-back + X combination (the consumer-era marks over the boot
  free state at a real geometry) is the M-B.11d-d payload-integration
  subject).

### 2026-12-17 — M-B.11d-d-1: the D16 OPEN POINT resolved — const-generic CAP, payload config 1024

PLAN §4 item 1 remainder (the M-B.11d decomposition, item 4 — the
block-list representation decision). LIBRARY (rust/buddy/src/alloc.rs)
+ the design §3.10 point-4 RESOLVED entry (commit 6834e42). The
payload bridge + the boot matrix are the NEXT sub-units (d-d-2/d-d-3).

- **THE DECISION (option (a))**: uniform ALLOC_LIST_CAP 64 → 1024, as
  a CONST GENERIC (`BuddyAllocModel<CAP>`). The derivation: the
  binding constraint is the o10 list (coalescing cannot pass
  MAX_PAGE_ORDER): m4096 DMA32 o10 ~768 entries (the below-4G free
  ~3 GB / 4 MiB); m2048 ~512; m512 ~124; m256 ~60; the theoretical
  maximum for ANY 4 GiB geometry = 1024 — the principled bound for the
  planned boot-matrix scope (the boot matrix IS the empirical capacity
  test — the overflow fail-louds). The alternatives rejected on the
  record: heap (no heap in the slice); interval/free-block (the
  LIST-ORDER semantics are observable — semantic drift for a
  reported-not-required memory figure); arena (faithful but a large
  re-representation for the same class — the future option if the .bss
  budget tightens). The cost: 1408·CAP bytes — CAP 1024 ≈ 1.375 MiB
  .bss (the const-zero statics precedent); the Memory: section figures
  move = the §3.4 image-specific class (the reg comparison covers the
  early protocol block ONLY — the Memory: line is the flag-boot
  opt-in; the check_meminfo hard checks [1]-[4] + the
  available+reserved == total identity hold).
- **THE CONST-GENERIC MECHANICS (the empirical discovery)**: the
  1.4 MB CAP-1024 model OVERFLOWS the 2 MiB libtest thread stack (the
  first CAP-raise attempt: the dump test + the unit tests both
  stack-overflowed). The resolution: CAP is a type parameter — the
  payload will instantiate `BuddyAllocModel<ALLOC_LIST_CAP>` (1024 —
  the static, no stack); the host tests + the oracle mirror instantiate
  64 (the M-B.11c footprint — capacity is behavior-neutral below the
  bound; the test files keep the BuddyAllocModel name via a local
  type alias + the TEST_CAP const; the overflow pin fills to TEST_CAP).
- **VERIFICATION**: cargo test -p buddy 96/96 (the footprint restored —
  no overflow); the oracle regressions — buddy-alloc DIFF-PASS 176
  lines + buddy-free DIFF-PASS 558 lines BOTH byte-identical (the
  mirror runs CAP 64 — the differential is capacity-neutral, as
  predicted); no_std build + check --all-targets + clippy buddy
  warning-free.
- **NOT YET**: the payload bridge (d-d-2: the del_pfn API for the
  ListSink deleted-events + the seeding + the full model prep (zone
  ranges / mobility / the pageblock mt map) + the conservation checks
  + the panic sentinel) + the boot matrix ×8 (d-d-3 — the empirical
  CAP-1024 capacity test at the real geometries).

### 2026-12-17 — M-B.11d-d-2/d-3: the payload bridge (D21 handoff) + the boot matrix ×8 — M-B.11d COMPLETE

PLAN §4 item 1 remainder (the M-B.11d decomposition, item 4 — the
payload integration path + the boot verification). The buddy unit
(M-B.11a-d) is COMPLETE. Evidence
`docs/evidence/mb11d-buddy-alloc-integration-20261217/`.

- **d-d-2 the payload bridge** (rust/buddy + rust/kernel-x86-64):
  - **del_pfn** (alloc.rs — the ListSink replay side): the value
    search + left shift (the LIST ORDER preserved; the del_head
    sibling); AllocError::NotListed (the replay discipline — the
    mirror's ListLog.deleted panic analogue). 3 pins (the mid-list
    removal / the not-listed fail-loud / the per-cell isolation) —
    suite 99 (89 alloc).
  - **The bridge** (main.rs — mb11_buddy_free_path restructured):
    MB11_ALLOC_MODEL static (BuddyAllocModel<ALLOC_LIST_CAP> — ~1.4
    MiB .bss, the const-zero fold; the .bss covered by the image
    reservation — link.ld ferrinux_image_end follows .bss — the model
    region never freed into the buddy) + the Mb11SeedSink (the
    ListSink replay — inserted → push_tail / deleted → del_pfn; the
    first failure RECORDED — the sentinel after the run) + the seeded
    run (free_model.run with the sink — the result materializes
    ~1.4 KiB on the 16 KiB boot stack — the M-B.11b peak 4496 B +
    the result ≈ 6 KiB, recorded) + the full prep (the zone ranges /
    the mobility gate / the pageblock mt map seeded WITHOUT the force
    — the memmap-walk timing; the LRU table empty at boot) + the
    per-cell conservation (the lens vs the free result's counts +
    Σ listed vs total_freed) + the sentinels (the marker + HALT
    pattern — panic_model_buddy_alloc_sink_fail / _conservation_cell /
    _conservation_total). The flag gate unchanged (the model runs
    under ferrinux.meminfo; the reg boots' protocol window untouched).
  - **The const-generic arg syntax**: `BuddyAllocModel<{
    buddy::ALLOC_LIST_CAP }>` (the braces form — the const item in
    the type-position generic arg needs the const-expr block).
- **d-d-3 the boot matrix ×8**: reg ×4 (m256/m512/m2048/m4096) strict
  protocol DIFF-PASS (compare_boot.py — conditions/e820/gaps/protocol
  byte-exact) + flag ×4 meminfo DIFF-PASS (check_meminfo.py hard
  checks [1]-[4]) + zonemap DIFF-PASS (check_zonemap.py). **0
  FERRINUX-PANIC-MODEL markers in all 8 captures** — the seeded
  bridge's conservation passed ALL FOUR real geometries; the
  sentinel-halt discipline (a violation → hlt → timeout verdict) —
  all 8 RAN-TO-END. **THE EMPIRICAL CAP-1024 TEST**: the m4096 o10
  list (predicted ~768 — the below-4G DMA32 free ~3 GB / 4 MiB) did
  NOT overflow; the theoretical bound (4 GiB / 4 MiB = 1024 — the
  single-zone single-range maximum the q35 layout never produces;
  the m4096 total 1048445 pages / 1024 = 1023.9) recorded in the
  evidence.
- **The Memory: figures** (the §3.4 image-specific class — reported):
  bss 83K → 1505K (+1422K — the model lists 1408·1024 = 1408K + the
  maps/counters), reserved 220K → 1652K, code 50K → 56K (the bridge);
  the loaded image grew only +6944 B (the code — the model is .bss).
  The replacement-side identity available+reserved == total HOLDS ×4
  (259968+1652=261620; 522112+1652=523764; 2094976+1652=2096628;
  4192128+1652=4193780); the TOTALs = the goldens (the e820-derived
  invariant); the zonelists lines golden-exact (m2048 524157; m4096
  1048445).
- **Verification**: cargo test -p buddy 99/99; the oracle
  regressions — buddy-alloc DIFF-PASS 176 + buddy-free DIFF-PASS 558
  byte-identical; no_std build + clippy buddy warning-free; the
  payload build (ABI checks pass; no new warnings — the pre-existing
  bad_asm_style only).
- **M-B.11 COMPLETE — the buddy unit (M-B.11a-d) COMPLETE**: the
  design §3.10 LANDED entry records the unit chain. The consumer-era
  unit's design analysis is NEXT (the runtime free path + the first
  allocator consumers — derived from baseline analysis per the
  mission rule; the seeded model + the page-state layer are the ready
  handoff).### 2026-12-17 — M-B.12a (started): the consumer-era design analysis — the runtime free path

PLAN §4 item 1 remainder (the buddy unit's follow-on). The analysis
section §3.11 (design doc) — the scope proposal + the chain recon +
the prepare reduction + the new surfaces + the verification/decomposition
proposals + the 5 open items. IN PROGRESS (the open-items refinement
is the next step; nothing counted complete).

- **The scope proposal**: M-B.12 = the runtime free path (the buddy
  model's free side — the runtime story's completion: the seeded
  model takes pages back; every consumer depends on it). The slab
  era = M-B.13+ (its own decomposition — NOT M-B.12 scope).
- **The chain recon (frozen cites)**: __free_pages :5655 →
  ___free_pages (put_page_testzero; the compound-tail loop dead — no
  compound) → __free_frozen_pages :2976 (the pcp_allowed_order gate:
  order > 3 direct; ≤ 3 the PCP path — the mt clamp (ISOLATE dead) +
  the FPI_NOLOCK llist dead + the trylock succeeds single-threaded →
  free_frozen_page_commit — the pcp commit + the batch/high drain
  free_pcppages_bulk :1486) → __free_pages_ok :1607 →
  __free_pages_prepare :1331-1474 → free_one_page :1569 (the FPI_NONE
  lock + the deferred llist dead + split_large_buddy → the
  __free_one_page merge core SHARED with the boot path — M-B.11b
  modeled it; the vmstat PGFREE not modeled — recorded).
- **The prepare reduction (the config pins verified)**: MEMCG/
  MEMORY_FAILURE/KASAN/PAGE_OWNER/PAGE_TABLE_CHECK/DEBUG_VM unset +
  INIT_ON_FREE/PAGE_PFN_ALLOC absent → the stub branches dead (D9).
  The alive surface: the page_type reset + the PAGE_FLAGS_CHECK_AT_
  PREP flag clear (covers PG_lru — the baseline CLEARS the LRU flag
  at free; the model's unmark_page_lru is the write-side analogue) +
  private=0; the VM_BUG_ON family — the harness no-op precedent.
- **The new model surfaces**: the single-drop refcount (the
  multi-ref consumers recorded out-of-slice) + the persistent pcp
  pageset (the D19 deferral materializes — order_to_pindex :655 +
  lists[NR_PCP_LISTS] + count/batch/high + the drain + the free_high
  tracking) + the D21 cross-boundary coalescing (the runtime-freed
  blocks merge with boot-era blocks — the model's lists are the
  shared state).
- **The 5 open items** (§3.11 point 7): the grammar letter (`W
  <pfn> <order>` proposed) / the unified pageset vs free-side-only
  tension (the D19 alloc-side pass-through vs the kernel's shared
  pageset — the real design decision) / the free_high/PCPF landing /
  the page_type visibility / the M-B.13 sequencing.

### 2026-12-17 — M-B.12a COMPLETE: the consumer-era design analysis — the runtime free path

PLAN §4 item 1 remainder (the buddy unit's follow-on). The analysis
section §3.11 (design doc) COMPLETE — the scope + the chain recon +
the reduction surface + the open-items resolutions + the
decomposition. The implementation units (M-B.12b/c/d) start from here.

- **The scope**: M-B.12 = the runtime free path (the buddy model's
  free side — the seeded allocation model takes pages back; every
  consumer unit depends on it). The slab era (SLUB=y — kmem_cache_
  init_late :1133 / vfs_caches_init :1185 — the first real consumers
  in the boot order) = M-B.13+ (its own decomposition).
- **The chain recon (frozen cites)**: __free_pages :5655 →
  ___free_pages (put_page_testzero; the compound-tail loop dead) →
  __free_frozen_pages :2976 (the pcp_allowed_order gate: order > 3
  direct __free_pages_ok; ≤ 3 the PCP path — the mt clamp (ISOLATE
  dead) + the FPI_NOLOCK llist dead + the trylock succeeds →
  free_frozen_page_commit) → __free_pages_ok :1607 →
  __free_pages_prepare :1331-1474 → free_one_page :1569 (the FPI_NONE
  lock + the deferred llist dead + split_large_buddy → the merge
  core SHARED with the boot path — M-B.11b modeled it; the vmstat
  PGFREE not modeled).
- **The prepare reduction (the config pins verified)**: MEMCG/
  MEMORY_FAILURE/KASAN/PAGE_OWNER/PAGE_TABLE_CHECK/DEBUG_VM unset +
  INIT_ON_FREE/PAGE_PFN_ALLOC absent → the stub branches dead (D9).
  The alive surface: the page_type reset + the PAGE_FLAGS_CHECK_AT_
  PREP flag clear (covers PG_lru — the baseline CLEARS the LRU flag
  at free; the model's unmark_page_lru is the write-side analogue) +
  private=0; the VM_BUG_ON family — the harness no-op precedent.
- **THE PAGESET RESOLUTION (the linchpin)**: the boot pageset
  (high_min = high_max = 0 / batch = 1 — BOOT_PAGESET :6080-6082) →
  nr_pcp_high returns 0 (the clamp + the !high early return) → the
  commit's drain gate never holds → nr_pcp_free takes the "PCP
  disabled or boot pageset" branch (high < batch → return 1) → every
  commit drains EXACTLY 1 page immediately → net-zero per record —
  **the D19 pass-through GENERALIZES to the free side**. The
  unified-vs-free-side-only tension dissolves; the persistent-state
  trigger recorded (pageset tuning — no procfs/sysctl in the slice).
  The free_high/PCPF tracking: state-only (count=1 bounds to_free ≤
  1 — the net effect identical). The page_type reset: observationally
  a no-op in the pfn-list model (membership IS the PageBuddy state).
- **The grammar proposal**: `W <pfn> <order>` (W unused in both
  record sets; the order explicit — the baseline frees at the given
  order; non-compound only).
- **The decomposition**: M-B.12a (this analysis) / M-B.12b (the
  library — the runtime free entry: the prepare reduction + the pcp
  commit/drain-1 pass-through + the free_one_page → merge core
  against the ALLOC model's owned lists + the single-drop refcount) /
  M-B.12c (the oracle corpus — the W records + the frozen fragments
  + the mirror — the differential) / M-B.12d (the payload
  integration — the flag-boot allocator exercise + the boot matrix).

### 2026-12-17 — M-B.12b LANDED: the library runtime free entry (the W semantics)

PLAN §4 item 1 (the M-B.12 decomposition's d-b). The library unit:
the runtime free path on the BuddyAllocModel (the D21 runtime owner)
+ the 15 unit pins. Design §3.11.1 the addendum.

- **The W entry** `free_page(pfn, order, lru_marked)` (alloc.rs):
  ___free_pages :5610 (the single drop — the W record IS the
  put_page_testzero; the FreeOnFreePage fail-loud = the
  pfn-in-free-block scan — the new AllocError variant) →
  __free_frozen_pages :2976 (the zone_of + the pcp_allowed_order
  gate) → the pcp path (order ≤ 3: prepare → the mt read →
  free_frozen_page_commit :2871 — the alloc_factor >>= 1 + the
  pindex commit + the free_high/PCPF tracking + the free_count
  accumulation → nr_pcp_high → 0 (!high) → nr_pcp_free → 1 (high <
  batch) → the drain-1 → free_pcppages_bulk :1486 — the round-robin
  + the mt RE-READ at drain :1521 → __free_one_page per drained
  page) OR the direct path (order > 3: prepare → split_large_buddy
  :1537 — the pageblock cap + the per-piece mt → the merge core).
- **The merge core** `free_one_page` (the model convention: the __
  prefix dropped) — the alloc-side transcription against the OWNED
  lists: the buddy lookup = find_listed (the scan over (zone, order,
  ALL mt) — membership IS PageBuddy; the found list's mt = the
  ACTUAL list — the list_del target); the pageblock guard (order ≥
  9 — the CURRENT pageblock mt + the mergeability gate); the
  change_pageblock_range (the buddy type match); the to_tail =
  buddy_merge_likely :902-917 (THE OBSERVABLE SURFACE — the HEAD-vs-
  TAIL insertion; the boot path's FPI_TO_TAIL :1665 does NOT apply
  at runtime — the free model's push_tail was exact THERE only).
- **The PcpState** (the per_cpu_pages mirror — mmzone.h:846-863;
  the harness_pcp_init copy): the boot pageset (high_min=high_max=0
  / batch=1 — BOOT_PAGESET :6080-6082) + count/flags/free_count/
  alloc_factor/lists/lens. PCP_LIST_CAP = 1 — the tightest faithful
  bound (the commit adds 1 + the drain-1 removes it in the SAME
  record — the overflow fail-loud = the structural violation; the
  pageset-tuning trigger recorded). The type conventions: the drain
  LOCAL i64 (the frozen int — the NEGATIVE intermediate :1524);
  usize elsewhere; expire (NUMA) unmodeled (single-node).
- **The LRU wiring** — the lru_marked parameter: the baseline
  clears PAGE_FLAGS_CHECK_AT_PREP (⊇ PG_lru — :1432) UNCONDITIONALLY
  (the harness's real flag); the counter-only table cannot
  self-condition per-pfn → the CALLER drives the unmark (the corpus
  driver tracks the mark state; the payload passes false). The
  backstops: LruNotMarked + FreeOnFreePage (precedes).
- **The derivation lesson**: the first-pass P7/P13 hand-derivations
  had an XOR slip (1024 ^ 512 = 1536, NOT 512); the pin failures
  caught it; the panic-instrumentation trace confirmed the model
  correct (buddy_pfn=1536); the pins re-derived (P7: W(1024,10) —
  the cross-piece merge; P13: W(1536,10) — the 512-aligned pfn puts
  piece 1's buddy outside the range → the cross-mt merge + the
  change_pageblock_range observable). The hand-derive-first + pin
  pattern earned its keep.
- **The pins (15 — P1-P14)**: the basic o0 head / the o0 merge /
  the buddy_merge_likely TAIL+HEAD (the observable positions) / the
  direct o4 ×2 / the split pageblock cap (the cross-piece merge) /
  the LRU mark+free + the LruNotMarked / the FreeOnFreePage ×2 /
  the ZoneOutOfRange ×2 / the free_high state-only (the resolution-
  3 bound — to_free=2 but the drain-1) / the conservation sequence
  (Σ listed += Σ 2^order) / the cross-mt + change_pageblock_range /
  the D21 realloc loop (W → rmqueue_smallest re-allocates).
- **The verification**: cargo test -p buddy 114/114; the no_std
  build + clippy buddy warning-free; the buddy-alloc DIFF-PASS 176
  + buddy-free DIFF-PASS 558 (unchanged); the payload build clean
  (the FreeOnFreePage sentinel arm); the boot regression smoke (reg
  2048) strict DIFF-PASS (the model +248 B .bss — the boot path
  unchanged; the full matrix = M-B.12d).

### 2026-12-17 — M-B.12c LANDED: the oracle corpus + the differential (W/P records)

PLAN §4 item 1 (the M-B.12 decomposition's d-c; design record
§3.11.2 — commit a9ae70c — + the addendum below). The differential
verification of the runtime free path (the M-B.11c-c pattern:
hand-derivations FIRST, the oracle authority, the mirror
byte-identical).

- **The corpus (23 scenarios)**: the grammar extended — `W <pfn>
  <order>` input records (base 0 — the I/X convention) STREAM-ORDERED
  interleaved with Q; the dump records `W` echo (pfn hex / order
  decimal) + `P <count> <lens_sum> <free_count> <flags>
  <alloc_factor>` (decimal) after EVERY W. Six W scenarios (B1-B6,
  hand-derived first, derivations pinned in scenarios.txt comments):
  B1 the D21 runtime-owner loop (Q → W → Q → W — the P free_count 1
  after both Ws pins the alloc-side `free_count >>= 1` :3418
  halving between them); B2/B3 the buddy_merge_likely :902-917
  TRUE/FALSE pair (the TAIL vs HEAD insert — the F record's list
  order "14 0" vs "0 14" — THE M-B.12b observable surface); B4 the
  direct path (order 4 > 3 bypasses the pcp — the P record ALL
  ZEROS); B5 the X→Q→W flow (the refcount linchpin + the prepare
  PG_lru clear / the model unmark balance); B6 the high-order pcp
  (resolution 3: to_free=4 but the drain-1 bound nets ONE page —
  the P free_count 4 → 8).
- **The frozen fragments (9 — 98 total)**: put_page_testzero /
  set_page_refcounted / pindex_to_order / nr_pcp_high / nr_pcp_free /
  free_pcppages_bulk / free_frozen_page_commit / __free_frozen_pages
  / ___free_pages (RUNTIME_FREE_FUNCTIONS in generate_oracle.py —
  anchors verified unique; provenance records the ranges + sha256).
  The refcount linchpin: the Q-success harness line mirrors the
  frozen __alloc_pages_noprof :5563-5564 (set_page_refcounted —
  count 1); W runs the frozen ___free_pages :5610
  (put_page_testzero — the plain-count model — meets it).
- **The harness M-B.12c extension block**: PageHead/PageCompound/
  PageTail never (THP unset — no compound pages in the slice);
  plain-count refcount stubs; alloc_tag + pgalloc_tag no-ops (the
  PAGE_ALLOC_TRACKING prepare-copy precedent); smp_processor_id 0
  (the single-CPU slice); guard(spinlock_irqsave) model no-op;
  list_last_entry; the PCPF flags; HPAGE_PMD_ORDER 9; clamp_t;
  kswapd_test_hopeless false; N_MEMORY/num_node_state 1;
  kswapd_clear_hopeless no-op. The W loud checks: NOT Reserved + NOT
  PageBuddy + NOT covered by a free block (the model's
  FreeOnFreePage symmetry). The X-attachment UNCHANGED (point 4 —
  W does NOT receive X; the trailing-X-after-W flow is caught by the
  harness's PageBuddy check).
- **The mirror (buddy_alloc_oracle_dump.rs)**: the unified Record
  stream (Q/W interleaved — the Q-only scenarios byte-identical, the
  restructure output-neutral — the 176-line predecessor evidence
  maintained within the 260); the pageblock map seed (the memmap
  walk reproduction — MOVABLE throughout the domain, both families)
  + the mobility gate (vm_total < 2048); the marked-set HashSet
  (the W's lru_marked driver); the W echo/P dump/conservation
  (Σ listed + Σ allocated == pre_total after EVERY W); the sanity
  pins B1-B6; 17→23 scenario assertion.
- **The two first-pass slips (the differential caught both — the
  recorded instances)**: (1) the W-pfn parse — the harness's first-
  pass `sscanf %lx` read "16" as 0x16=22 (the corpus convention is
  base 0 — decimal default); corrected to strtoul base 0. (2) The
  free_count "not modeled" reduction LIFTED — the two-writer census
  (the grep: the free-side commit += :2909-2910 + the alloc-side
  rmqueue_pcplist >>= 1 :3418) showed the halving IS observable via
  the P record; the model now models it; B1 pins it. Plus the
  citation corrections (the free_pcppages_bulk internals audit —
  list_last_entry :1521 / list_del :1526 / mt re-read :1523 /
  count :1527-1528 / __free_one_page :1530 / tracepoint :1531 —
  corrected across alloc.rs + design + generate_oracle.py).
- **The verification**: buddy-alloc DIFF-PASS 260 dump lines (23
  scenarios) + buddy-free DIFF-PASS 558 (unchanged); cargo test -p
  buddy 114/114 (the mirror's sanity pins B1-B6 included). NEXT:
  M-B.12d — the payload integration (the flag-boot allocator
  exercise — the Q sequence + the W sequence over the seeded model +
  the conservation sentinel; D17 silent-on-success; the boot matrix
  ×8).

### 2026-12-17 — M-B.12d LANDED: the payload integration + the boot matrix ×8 — M-B.12 COMPLETE

PLAN §4 item 1 (the M-B.12 decomposition's d-d; design §3.11.3).
The flag-boot allocator exercise + the boot matrix. **M-B.12
(a/b/c/d) COMPLETE — the buddy runtime free path COMPLETE.**

- **The exercise** (mb12_allocator_exercise — rust/kernel-x86-64/src/
  main.rs; inside the flag-gated mb5c_memory_accounting, immediately
  after mb11_buddy_free_path — the model seeded): the deterministic
  Q/W sequence over the seeded allocation model — Q1/Q2 o0 (gfp 8 /
  flags 0 — the corpus-verified decode: mt 0 UNMOVABLE / highest 2;
  the mt-0 request over the MOVABLE-seeded lists exercises the
  fallback family) → W o0 ×2 (the pcp path — commit + drain-1) →
  Q3 o2 → W o2 (the high-order pcp — the B6 resolution-3 bound) →
  Q4 o4 → W o4 (the DIRECT path — order > 3 bypasses the pcp — the
  B4 shape). The check level = the INVARIANTS (the expected pfns are
  geometry-dependent): the conservation (the D22: Σ listed + Σ
  allocated == pre_total after EVERY Q/W) + the pcp structure (the
  M-B.12c drain-1 bound: count == 0 ∧ lens_sum == 0 after every W)
  + the loop closure (Σ listed == pre_total ∧ allocated == 0 — the
  net-zero D21 shape). Every Q's Ok(Some) a HARD expectation (the
  real geometries carry thousands of free pages). SILENT on success
  (D17); the runtime sentinels fail-loud (D16): runtime_fail (the
  AllocError family) / runtime_exhausted (a Q's Ok(None)) /
  runtime_conservation (the D22 invariant) / runtime_pcp (the
  drain-1 bound). The alloc_error_text helper extraction (the
  alloc-seed sink sentinel reuses it — behavior-identical).
- **The boot matrix ×8** (evidence docs/evidence/mb12d-runtime-free-
  integration-20261217/): reg ×4 (no flag — the strict protocol gate;
  compare_boot.py DIFF-PASS vs the per-config reference goldens) +
  flag ×4 (ferrinux.meminfo — the exercise path; check_meminfo.py +
  check_zonemap.py DIFF-PASS per config). **0 FERRINUX-PANIC-MODEL
  markers ×8** — the exercise (conservation + pcp structure) passed
  ALL FOUR real geometries; RAN-TO-END ×8. The exercise ran in the
  flag captures (the linear flow: mb11 seed → mb12 exercise → the
  "Memory:" print, which appeared — the flow reached past mb12; the
  reg captures do NOT reach it — the flag gate).
- **The Memory: figures** (the [5] reported-not-required class —
  §3.4): code 71K / rwdata 1421K / rodata 2K / bss 83K / reserved
  1668K. The TOTALs = the goldens (261620/523764/2096628/
  4193780); the available+reserved == total identity HOLDS ×4.
- **THE FOOTPRINT FINDING** (recorded, NOT an M-B.12d regression —
  M-B.12b's): vs M-B.11d-d (bss 1505K / rwdata 0K), M-B.12d is bss
  83K / rwdata 1421K — the ~1.4 MiB MB11_ALLOC_MODEL moved .bss →
  .data (nm: MB11_ALLOC_MODEL `d`/.data; MB11_BUDDY_MODEL `b`/.bss).
  **The root cause**: M-B.12b added the pcp: PcpState field;
  PcpState::new() sets batch: BOOT_PAGESET_BATCH (= 1 — NON-ZERO). A
  static whose const initializer contains ANY non-zero byte is placed
  in .data (PROGBITS — loaded), NOT .bss (NOBITS — zero-filled) — the
  single non-zero batch=1 byte pushes the ENTIRE model into .data.
  Pre-M-B.12b the model had no pcp field → all-zero const → .bss
  (the M-B.11d-d "const-zero fold"). M-B.12b/c never booted with the
  "Memory:" line (M-B.12b's smoke was reg-only; M-B.12c is
  library/oracle-only) — the shift surfaced only at M-B.12d (the
  first flag boot). **Correctness impact NONE** — the .data placement
  is MORE robust for the pcp init (the .data section is LOADED with
  its initial values — pcp.batch=1 correctly present; the .bss
  placement would rely on the bootloader/QEMU zeroing — the payload
  has NO general .bss zeroing loop, entry32 clears only
  early_pgtable). **Footprint impact** (benign): payload.bin ~110K →
  1.5 MB (the .data 1456K ~99.9% zeros — objcopy dumps it); the
  on-disk image stays SMALL (gz_size 25K — the zeros compress; image
  35K); reserved 1652K → 1668K (+16K — the code growth 56K→71K +
  alignment; the model is covered by the image reservation either way
  — ferrinux_image_end follows .bss). **The compaction option** (a
  FOLLOW-UP candidate — NOT this unit): a library new_zero()
  (all-zero const → .bss) + a runtime init_boot_pageset() (the mb11
  prep calls it before the mb12 exercise), OR explicit .bss zeroing
  in the entry code (the baseline head_64.S precedent) so .bss is
  protocol-reliably zeroed. BOTH trade the current robustness (the
  .data loads batch=1 explicitly) for the footprint (1.5 MB → ~110K)
  — a separate engineering decision, recorded not actioned.
- **The verification**: cargo test -p buddy 114/114; the buddy
  no_std build + clippy warning-free; the kernel-x86-64 build clean
  (the 8 clippy warnings pre-existing — M-B.8/M-B.9 code, not mb12);
  the buddy-alloc DIFF-PASS 260 + buddy-free 558 (unchanged — the
  library unit touches no oracle surface in M-B.12d); the boot matrix
  ×8 DIFF-PASS + 0 markers.

### 2026-12-17 — M-B.12e LANDED: the BSS initialization fix + the model compaction

The follow-up to the M-B.12d footprint finding (the user directive:
"Address the BSS initialization issue properly without relying on
QEMU-specific zeroing behavior"). Design §3.11.4; evidence
docs/evidence/mb12e-bss-init-compaction-20261217/. TWO fixes:

- **(1) The BSS initialization fix (explicit zeroing — no QEMU
  reliance)**: the payload had NO general .bss zeroing loop (entry32
  cleared only early_pgtable); the .bss statics (MB11_BUDDY_MODEL et
  al.) relied on the bootloader's / QEMU's zeroed RAM ("latent-benign
  by layout luck"). The fix: entry32 clears .bss explicitly — the
  baseline head_32.S:80-88 primitive ("Clear BSS first so that there
  are no surprises"): `movl $ferrinux_bss_start, %edi; movl
  $ferrinux_bss_end, %ecx; subl %edi, %ecx; shrl $2, %ecx; xorl %eax,
  %eax; rep stosl`. Placement safety: at cs_reloaded, esp =
  boot_stack_top (the stack EMPTY — the :118-120 pushes were popped by
  the :120 lretl), so zeroing the boot_stack region (inside .bss, the
  .boot_bss tail) is harmless. 32-bit flat addressing (paging not yet
  on) covers .bss (< 4 GiB). DISASSEMBLY-VERIFIED (the rep stos at
  0x1000036, correct operands). The .bss init is now
  protocol-guaranteed, NOT QEMU-dependent.
- **(2) The model compaction (.data → .bss)**: with .bss reliably
  zeroed, the .bss placement is viable — restoring the M-B.11d-d
  "const-zero fold" + the compact payload. The library additions
  (ADDITIVE — new() unchanged, the oracle/mirror/tests keep it):
  PcpState::new_zero() (the all-zero pcp, batch=0);
  BuddyAllocModel::new_zero() (the all-zero model — .bss-foldable
  static); BuddyAllocModel::init_boot_pageset() (the RUNTIME boot
  pageset — high_min=high_max=0, batch=1, page_alloc.c:6080-6082, the
  per_cpu_pages_init :6332-6352 runtime-state precedent; MUST precede
  any pcp read — nr_pcp_free's `high < batch` branch :2801-2802 needs
  batch=1 for the drain-1 bound). The payload: MB11_ALLOC_MODEL →
  new_zero() (.bss); mb11 prep step 2b → init_boot_pageset() (before
  the mb12 exercise — the first pcp reader; the ordering guarantee).
  The pins P15-P18 (new_zero all-zero / init applies / new_zero+init ==
  new / the drain-1 identical).
- **The footprint resolution**: MB11_ALLOC_MODEL `d`→`b` (.data→.bss);
  .data 1456K→64 bytes; .bss 83K→1513K; **payload.bin 1531952 (1.5 MB)
  → 76160 (74 KB) — 20x reduction**; image 35968→33344; gz 25573→
  22950. The Memory: m2048: 0K rwdata / 1505K bss (the M-B.11d-d
  placement restored); available+reserved == total HOLDS (2094960+1668
  = 2096628 — the TOTAL = the golden). The M-B.12d footprint finding
  RESOLVED.
- **The verification**: cargo test -p buddy 118/118 (108 alloc-tests
  incl. P15-P18 + 1 alloc-dump + 1 free-dump + 8 free); the buddy
  no_std build + clippy 0 buddy-crate warnings; the buddy-alloc
  DIFF-PASS 260 + buddy-free 558 (unchanged — additive); the boot
  matrix ×8 (reg ×4 strict compare_boot DIFF-PASS + flag ×4
  meminfo/zonemap DIFF-PASS; 0 FERRINUX-PANIC-MODEL markers ×8 — the
  exercise's drain-1 bound passed with the RUNTIME pageset + the model
  in .bss; RAN-TO-END ×8); the .bss zeroing disassembly-verified.

### 2026-12-17 — M-B.13a (started): the slab era design analysis — initial scope recon

The first real consumers of the buddy allocator (the slab era —
SLUB=y). The initial source recon (the M-B.11a/M-B.12a pattern:
design analysis FIRST):

- **The boot chain** (init/main.c start_kernel → mm_core_init
  mm_init.c:2641): `memblock_free_all` (:2668 — the buddy init,
  M-B.11b) → `mem_init` (:2669 — the Memory: print, THE CURRENT
  SLICE ENDPOINT) → `kmem_cache_init` (mm_init.c:2670 — **SLUB's
  entry, M-B.13's starting point**). The slice extends past mem_init
  into the slab init. Later consumers: `kmem_cache_init_late`
  (main.c:1133 — slab merge/sysfs) + `vfs_caches_init` (main.c:1185 —
  dentry/inode caches).
- **The SLUB scope** (mm/slub.c 10234 lines + mm/slab.h 962 +
  include/linux/slab.h 1461 = ~12.6K): `kmem_cache_init`
  (slub.c:8741) = the boot caches (`kmem_cache_node` / `kmem_cache`
  via `create_boot_cache`) → `bootstrap` (switch boot→real caches) →
  `setup_kmalloc_cache_index_table` + `create_kmalloc_caches` (the
  kmalloc caches) → `bootstrap_kmalloc_sheaves` (the SHEAVES feature
  — v7.3.9's new per-CPU layer) → `init_freelist_randomization`
  (DISABLED — SLAB_FREELIST_RANDOM unset) → `cpuhp_setup_state_
  nocalls` → `pr_info("SLUB: HWalign=%d, Order=%u-%u, MinObjects=%u,
  CPUs=%u, Nodes=%u")` — **THE OBSERVABLE boot line** (the golden
  differential surface).
- **The allocation path** (the "first real consumer" aspect):
  `slab_alloc_node` (slub.c:4975) → `slab_pre_alloc_hook` →
  `kfence_alloc` → `apply_strict_numa_policy` → `alloc_from_pcs`
  (the PER-CPU fast path — v7.3.9's sheaves/pcs layer) →
  `___slab_alloc` (:4539 — the slow path: per-CPU partial → node
  partial → new slab from buddy) → `slab_post_alloc_hook`. The
  structures: `struct slab` (slab.h:116) + `struct kmem_cache`
  (slab.h:240) + `kmem_cache_cpu`/`kmem_cache_node` (per-CPU/per-node).
- **The config pins** (the reference .config): CONFIG_SLUB=y;
  MEMCG unset (no memcg hooks); SLAB_MERGE_DEFAULT=y (slab merging);
  SLAB_FREELIST_RANDOM/HARDENED unset; SLUB_STATS unset;
  SLUB_DEBUG=y but SLUB_DEBUG_ON unset (compiled, off by default);
  SYSFS=y (the slab sysfs interface).
- **The open scope questions** (for the M-B.13a decomposition — to
  resolve by source analysis + recorded decisions): (1) how deep the
  slice goes — `kmem_cache_init` (SLUB core init + the observable
  line) vs the allocation path (kmalloc/kmem_cache_alloc → per-CPU →
  slab → buddy) vs `vfs_caches_init` (the dentry/inode consumers);
  (2) the v7.3.9 sheaves/pcs per-CPU layer's complexity (new vs the
  classic per-CPU freelist); (3) the reductions (single-CPU/single-
  node/no-memcg/no-debug boot slice); (4) the observable surface
  (the SLUB: line + the allocation behavior — the differential
  authority). The decomposition proposal follows the M-B.11/M-B.12
  pattern (analysis → library → oracle differential → payload
  integration + boot matrix).

### 2026-12-17 — M-B.13a design analysis RECORDED: the slab era (SLUB) roadmap (§3.12)

The full M-B.13a design analysis (the initial recon above → the
complete roadmap). Design §3.12. SLUB ~12.6K lines with v7.3.9's NOVEL
sheaf-based per-CPU allocator — the largest subsystem since the boot
protocol. The analysis is the ROADMAP (the per-subunit implementation
does the detailed chain reconstruction).

- **The boot chain + slice extension**: the slice ends at mem_init
  (mm_init.c:2669); the baseline continues mm_core_init → kmem_cache_
  init (:2670 — SLUB entry) → kmem_cache_init_late (main.c:1133) →
  vfs_caches_init (main.c:1185). M-B.13 EXTENDS the slice past
  mem_init; the SLUB init runs over the SEEDED buddy model (the slab
  pages via alloc_slab_page → alloc_pages → buddy).
- **The architecture**: kmem_cache (slab.h:240 — cpu_sheaves/size/
  oo/sheaf_capacity/per_node) + slab (slab.h:116 — objects/counters) +
  the v7.3.9 sheaf per-CPU layer (slab_sheaf objects[] LIFO +
  slub_percpu_sheaves main/spare/rcu_free — slub.c:430-453) +
  kmem_cache_node (partial lists). The alloc: kmem_cache_alloc →
  slab_alloc_node (:4975) → alloc_from_pcs (:4833 FAST — sheaf pop) →
  ___slab_alloc (:4539 SLOW — node partial → allocate_slab :3447 →
  alloc_slab_page → BUDDY). The geometry: calc_slab_order (slub_min_
  order 0 / slub_max_order PAGE_ALLOC_COSTLY_ORDER 3).
- **THE observable surface** (the differential targets): the golden
  boot line `SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1`
  (VERIFIED in reference-defconfig-boot.log + reference-m256-boot.log —
  the inputs: cache_line_size L1_CACHE_BYTES 64 / slub_min_order 0 /
  slub_max_order 3 / slub_min_objects 0 / nr_cpu_ids 4 / nr_node_ids
  1) — the payload differential target for the slice extension; + the
  alloc/free behavior (oracle); + the consumers (vfs_caches_init).
- **The reductions**: MEMCG/FREELIST_RANDOM/FREELIST_HARDENED/
  SLUB_STATS unset; SLUB_DEBUG=y but _ON unset; SLAB_MERGE_DEFAULT=y;
  SYSFS=y; single-threaded BSP (nr_cpu_ids=4 configured, BSP-local
  state); single node; kfence/SLAB_TINY unset.
- **The decomposition** (M-B.13a-f, dependency order — ALL scopes
  required): a (analysis — this) / b (the core library: structures +
  geometry + the init chain kmem_cache_init + the "SLUB:" line) / c
  (the sheaf per-CPU + the alloc/free paths + the buddy interaction) /
  d (the oracle differential) / e (the payload integration + the boot
  matrix — the slice extension) / f (the consumers vfs_caches_init).
  Refines per subunit (the M-B.11d-d pattern).
- **The 6 open items** (resolve by the subunit's chain reconstruction —
  recorded, NOT user questions): the sheaf refill/flush/RCU machinery
  (the v7.3.9 novelty — deepest complexity); slab merging
  (SLAB_MERGE_DEFAULT=y observability); the sysfs interface (kobj —
  likely out of the boot slice); the kmalloc cache index table; the
  SLUB_DEBUG compiled-but-off boundary; the consumer caches' geometry.

### 2026-12-17 — M-B.13b (in progress): the SLUB core library — the geometry core LANDED

The first piece of M-B.13b (the §3.12 decomposition: the core library
= structures + geometry + init chain + the "SLUB:" line). The GEOMETRY
CORE (the most self-contained, testable foundation — pure functions
of size/config, hand-derivation-pinnable):

- **The crate scaffold**: rust/slub/ (Cargo.toml — no_std lib,
  edition 2021, depends on buddy; workspace member added; src/lib.rs
  — #![no_std] #![forbid(unsafe_code)] + the module header;
  src/geometry.rs; tests/geometry_tests.rs).
- **The geometry core** (src/geometry.rs — every item cites the
  frozen baseline): the constants (PAGE_SHIFT 12 / PAGE_SIZE 4096 /
  MAX_PAGE_ORDER 10 (mmzone.h:31) / MAX_OBJS_PER_PAGE 32767
  (slub.c:311 "slab.objects is u15") / OO_SHIFT 16 / OO_MASK / ENOSYS
  38); fls / fls64 (the bit-position helpers, bitops.h); get_order
  (getorder.h — the non-constant path: size--; >>= PAGE_SHIFT; fls64);
  order_objects (slub.c:607); the KmemCacheOrderObjects pack
  (oo_make/oo_order/oo_objects, slub.c:612-630); calc_slab_order
  (slub.c:7692 — the smallest order whose waste fits the fraction);
  calculate_order (slub.c:7712 — the full order selection: min_objects
  from nr_cpus (4*(fls(nr_cpus)+1)), the fraction 16/8/4/2 waste loop,
  the MAX_OBJS_PER_PAGE guard, the -ENOSYS fallback). The OrderConfig
  struct parameterizes the tunables (slub_min_order/max_order/
  min_objects + num_present_cpus/nr_cpu_ids).
- **The pins (G1-G10, hand-derived FIRST)**: fls/fls64 bit positions;
  get_order representative sizes (1/4096/4097/8192/8193/32768);
  order_objects; the oo-pack round-trip + the contract boundary;
  calc_slab_order (incl. the no-satisfy → max_order+1 case);
  calculate_order with the boot config (min_order 0 / max_order 3 /
  min_objects 0→16 from nr_cpus 4: size 16/64/256→0, 4096→3,
  5000→3); the nr_cpus<=1 fallback (→ nr_cpu_ids); the explicit
  min_objects override; the -ENOSYS path (size 5 MB → -38).
- **The G5 discovery (the oo-pack contract)**: the round-trip test
  first used order=10/size=64 → order_objects=65536 > OO_MASK (65535)
  → the pack OVERFLOWS into the order bits. The baseline avoids this
  via MAX_OBJS_PER_PAGE (32767 — "slab.objects is u15") +
  calculate_order's step-4 guard (order_objects > MAX_OBJS_PER_PAGE →
  the special path), so oo_make is only called with order_objects
  <= 32767 < 65536. The pin fixed to the in-contract combos +
  documents the boundary. (The derive-first + pin pattern earned its
  keep again — the contract surfaced by the test.)
- **The verification**: cargo test -p slub 10/10; the no_std build
  (x86_64-unknown-none) clean; clippy 0 slub-crate warnings (the
  doc-list-marker formatting fixed — the "+ " line-start markdown
  list interpretation); the buddy crate unaffected (workspace builds).
- **The struct-page coupling (design §3.12 point 7 — the page-model
  reconciliation, DERIVED)**: the baseline SLUB's `struct slab`
  (slab.h:116-134) is a VIEW OVER `struct page` (the SLAB_MATCH
  static asserts pin the field offsets; `__free_slab` slub.c:3522-
  3537 does `slab_page(slab)` / `compound_order(page)` /
  `free_frozen_pages(page, order)` — the slab IS the folio's first
  page). The slice's buddy model is PFN-BASED (no struct-page table).
  **The modeling decision (derived from source)**: the SLUB model is
  PFN-LEVEL — a slab = a pfn RANGE (the order-N buddy allocation) + a
  slab-metadata entry (slab_cache/freelist/inuse/objects — a side
  table keyed by the base pfn, NOT a struct-page view); an object = a
  byte OFFSET within the slab's pfn range. This REPRODUCES the
  observable behavior (object addresses, slab alloc/free ↔ buddy, the
  "SLUB:" line) with the pfn-based representation — the struct-page
  fields are INTERNAL metadata (the mission's ABI/behavior contract is
  about OBSERVABLE semantics, not the internal C representation; the
  differential is the fidelity authority). Consequence: the slice
  needs a slab-metadata table (a NEW M-B.13b surface; the struct-page
  table itself stays out of scope).
- **The cache descriptor (src/cache.rs — M-B.13b continued)**: the
  slab_flags reference-config bit layout — the enum _slab_flag_bits
  (slab.h:26-70) positions are CONFIG-DEPENDENT (#ifdef members); the
  reference .config verified: MEMCG/DEBUG_OBJECTS/KASAN/KFENCE/
  FAILSLAB/SLAB_OBJ_EXT unset/absent, SLUB_TINY unset → the enum
  compacts (NOLEAKTRACE=11, NO_MERGE=12, NO_USER_FLAGS=13,
  RECLAIM_ACCOUNT=14, OBJECT_POISON=15, CMPXCHG_DOUBLE=16,
  NO_SHEAVES=17, FLAGS_LAST_BIT=18). The KmemCache structure (the
  SCOPED geometry/init/alloc fields: flags/object_size/size/inuse/
  offset/align/oo/min/allocflags/sheaf_capacity/name — the deferred
  fields tracked per §3.12 point 7: cpu_sheaves/per_node M-B.13c,
  reciprocal_size internal-opt observable-inert, ctor/refcount/list/
  kobj sysfs out-of-slice). The KmemCacheArgs + the ALIGN/ALIGN_DOWN/
  IS_ALIGNED helpers. The pins C1-C4 (the flag bit layout + the
  boot-cache combo + the debug-mask 0x87 + the align helpers + the
  args defaults). 14/14 slub tests; no_std build + clippy 0 slub
  warnings.
- **The cache geometry (src/cache.rs + src/kmalloc.rs — M-B.13b
  continued)**: `calculate_sizes` (slub.c:8020-8173, the debug-off
  reference path) — the word-align (ALIGN(object_size, 8)), the
  inuse/offset computation (the freelist-pointer placement: the
  RCU/poison/ctor/redzone branch → after-the-object + the word; the
  explicit use_freeptr_offset branch; else ALIGN_DOWN(object_size/2, 8)
  near the middle), the object align (ALIGN(size, s->align)), the slab
  order (calculate_order), the allocflags (__GFP_COMP + the
  DMA/DMA32/RECLAIMABLE bits), the sheaf capacity (the non-kmalloc
  caches only), and the oo/min order-objects. `calculate_sheaf_
  capacity` — the SLUB_TINY/debug-flags + SLAB_NO_SHEAVES/NOLEAKTRACE
  gates → 0, the base formula (size >= PAGE_SIZE → 4 / >= 1024 → 12 /
  >= 256 → 26 / else 60), the kmalloc-bucket adjustment
  (struct_size_t(slab_sheaf, objects, cap) = 32 + cap*8 →
  kmalloc_size_roundup → (size-32)/8), and the args->sheaf_capacity
  floor. The kmalloc bucket geometry (src/kmalloc.rs) — the
  kmalloc_info[] sizes + kmalloc_size_index[24] tables (slab_common.
  c:888/772) + kmalloc_size_roundup (the slab_common.c:799
  slab-bucket/page-order/edge paths); the x86-64 minalign ==
  ARCH_KMALLOC_MINALIGN == 8 (no per-arch bucket re-alignment → a
  kmalloc cache object_size == kmalloc_info[idx].size) verified from
  slab_common.c:1018-1021 + the arch constants (ARCH_SLAB_MINALIGN 8,
  no ARCH_DMA_MINALIGN override). The GFP constants (the
  reference-config gfp_types.h enum bits — KASAN_HW_TAGS/LOCKDEP unset
  → contiguous: __GFP_COMP 1<<18, __GFP_DMA 1<<0, __GFP_DMA32 1<<2,
  __GFP_RECLAIMABLE 1<<4). The KmemCacheArgs gained the align + ctor
  fields (manual Debug — the ctor fn-pointer has no Debug impl). Key
  source-derived facts: the boot caches (SLAB_NO_SHEAVES) → sheaf 0;
  the kmalloc caches SKIP the sheaf calc (is_kmalloc_cache gate — they
  bootstrap sheaves later); slub_debug_orig_size false for the
  reference config (the slub_debug static key FALSE — SLUB_DEBUG_ON
  unset, no slub_debug=); s->align never 0 (create_boot_cache →
  calculate_alignment, align >= ARCH_KMALLOC_MINALIGN 8). The pins
  K1-K3 (the bucket tables + roundup + the sheaf bucket adjustment) +
  S1-S3 (the sheaf gates/formula/floor) + Z1-Z9 (calculate_sizes:
  common/no-sheaves/kmalloc-skip/hwcache-align/order3/rcu-freeptr/
  ctor-freeptr/allocflags/order-failure); 32/32 slub tests (the
  hand-derivations all passed first-run); no_std build + clippy 0;
  buddy 118 + oracle buddy-alloc 260 / buddy-free 558 unaffected.
- **The "SLUB:" banner + cache-line geometry (src/init.rs — M-B.13b
   continued)**: `cache_line_size()` (include/linux/cache.h:104 —
   L1_CACHE_BYTES; arch/x86/include/asm/cache.h:8-9 — L1_CACHE_SHIFT =
   CONFIG_X86_L1_CACHE_SHIFT, the reference defconfig pins 6 → 64-byte
   lines) + the slub tunables (the reference-config defaults:
   `slub_min_order` 0 (slub.c:7662), `slub_max_order` =
   PAGE_ALLOC_COSTLY_ORDER 3 (slub.c:7663-7664, SLUB_TINY unset),
   `slub_min_objects` 0 (slub.c:7665)) + the "SLUB:" banner
   (`kmem_cache_init`'s `pr_info` slub.c:8799-8802 — THE first
   observable, the payload differential target). `write_slub_banner`
   formats the message content (core::fmt::Write — no alloc; the
   printk time prefix + log level + the console's CR-before-LF are the
   payload/console layer's job, M-B.13e). The golden: "[ 0.079371]
   SLUB: HWalign=64, Order=0-3, MinObjects=0, CPUs=4, Nodes=1" (the
   inputs: cache_line_size 64, slub_min/max_order 0/3, slub_min_objects
   0, nr_cpu_ids 4 the harness smp=4, nr_node_ids 1 single node). The
   pins I1-I3 (the cache-line/tunables + the reference banner + the
   formatting generality); 35/35 slub tests (the hand-derivations
   passed first-run); no_std build + clippy 0; buddy 118 unaffected.
- **The boot-cache creation geometry (src/boot.rs — M-B.13b
   continued)**: `calculate_alignment` (slab_common.c:128-150 — the
   HWCACHE_ALIGN ralign halving loop `while (size <= ralign/2) ralign
   /= 2` + "the hardware cache alignment cannot override the specified
   alignment" + the `arch_slab_minalign()` floor + `ALIGN(align,
   sizeof(void*)=8)`) + the arch constants (`ARCH_SLAB_MINALIGN` 8 —
   slab.h:633-634 generic default, x86 no override verified;
   `arch_slab_minalign()` slab.h:643-646; `ARCH_KMALLOC_MINALIGN` 8 —
   slab.h:610-627, x86 defines neither ARCH_HAS_DMA_MINALIGN nor
   ARCH_DMA_MINALIGN) + `create_boot_cache` (slab_common.c:711-740 —
   the `ARCH_KMALLOC_MINALIGN` floor + the `SLAB_KMALLOC` guarantee
   `max(align, 1U << (ffs(size)-1))` = the largest power-of-two
   divisor + `kmem_args.align = calculate_alignment(...)` + the
   `do_kmem_cache_create` GEOMETRY path (slub.c:8815-8864: name/
   size/object_size/flags — `kmem_cache_flags` is the IDENTITY for the
   reference config: slub_debug 0 (SLUB_DEBUG_ON unset, slub.c:1016-
   1020) + slub_debug_string NULL + align/ctor + `calculate_sizes`;
   the -EINVAL panic on order failure; the HARDENED_USERCOPY params
   inert — config unset; the per-CPU sheaves/node-init/sysfs parts are
   M-B.13c; `s->refcount = -1` out of slice). The boot-cache inputs
   are REFERENCE-BINARY disassembly facts (evidence
   mb13b-boot-cache-geometry-20261217 — vmlinux.unstripped carries no
   BTF/DWARF, so the sizes/flags are the compiled immediates at the
   kmem_cache_init call sites): kmem_cache_node — size 64 + flags
   0x20010 (HWCACHE_ALIGN|NO_SHEAVES; NO_OBJ_EXT = __SLAB_FLAG_UNUSED
   — SLAB_OBJ_EXT unset); kmem_cache — size `nr_node_ids*16 + 184` =
   200 (offsetof per_node 0xb8 + per_node_ptrs 16 = two pointers
   barn+node, slab.h:232-235) + flags 0x20010; `slab_state = PARTIAL`
   (1) between the two creates. Cross-checks: sizeof(kmem_cache_node)
   = qspinlock 4 + pad 4 + nr_partial 8 + partial 16 + [SLUB_DEBUG:
   nr_slabs 8 + total_objects 8 + full 16] = 64 ✓; the names
   (.rodata "kmem_cache_node"/"kmem_cache") ✓. The pins A1-A5 (the
   arch constants + the no-HWCACHE max/floor + the ralign loop + the
   override protection + the KMALLOC align floor end-to-end) + B1-B3
   (the two real boot caches' full geometry — kmem_cache_node: align
   64/size 64/offset 32/oo (0,64); kmem_cache: align 64/size 256/
   inuse 200/offset 96/oo (0,16) — + the 5 MiB order-failure panic
   via catch_unwind: "Creation of kmalloc slab huge size=5242880
   failed. Reason -22"). A5 caught one hand-derivation arithmetic
   slip (size 24: 24 <= 16 is FALSE → ralign stops at 32, not 16) —
   the mirror was right, the pin corrected. 43/43 slub tests; no_std
   + clippy 0; buddy 118 + oracle 260/558 unaffected.
- **The kmalloc cache creation geometry (src/kmalloc.rs — M-B.13b
   continued)**: the `enum kmalloc_cache_type` reference-config
   resolution (slab.h:711-739 — ZONE_DMA=y → KMALLOC_DMA distinct = 2
   after RECLAIM; MEMCG/SLAB_OBJ_EXT unset → CGROUP/NO_OBJ_EXT alias
   NORMAL; SLUB_TINY unset → RECLAIM distinct = 1; PARTITION_CACHES
   unset → NR 0; **NO KMALLOC_DMA32 enumerator in this tree** — DMA32
   is not a separate cache type) + NR_KMALLOC_TYPES 3 + the name table
   (the INIT_KMALLOC_INFO macro slab_common.c:872-882 — "kmalloc-" /
   "kmalloc-rcl-" (SLUB_TINY unset) / **"dma-kmalloc-"** (ZONE_DMA=y —
   NOT "kmalloc-dma-") × the short sizes 96/192/8/16/32/64/128/256/
   512/1k/2k/4k/8k; idx 0 = the never-created zero-size sentinel) +
   the per-type flags (`new_kmalloc_cache` slab_common.c:975-999 —
   NORMAL 0 / RECLAIM SLAB_RECLAIM_ACCOUNT (the distinct-enumerator
   branch) / DMA SLAB_CACHE_DMA; the MEMCG/OBJ_EXT/PARTITION branches
   compiled out; the `!mem_cgroup_kmem_disabled()` block skipped —
   the stub returns true with MEMCG unset, memcontrol.h:1827-1830;
   `create_kmalloc_cache` ORs SLAB_KMALLOC → 0x8/0x4008/0x28) +
   `__kmalloc_minalign()` (slab_common.c:959-968 — max(dma_get_cache_
   alignment()=1 (dma-mapping.h:729-735 — x86 no ARCH_HAS_DMA_MINALIGN),
   arch_slab_minalign()=8) = 8; the DMA_BOUNCE branch compiled out —
   config unset; 8 > ARCH_KMALLOC_MINALIGN FALSE → no bucket
   re-alignment, aligned_idx == idx, the MIPS-only path dead) + the
   creation index sequence (`create_kmalloc_caches` slab_common.c:
   1043-1049 — idx 1 (MIN_SIZE 8 <= 32), idx 2 (8 <= 64), then
   SHIFT_LOW 3..=SHIFT_HIGH 13; type-major loop → 3 × 13 = 39 caches;
   the `!kmalloc_caches[type][aligned_idx]` guard always passes) +
   `create_kmalloc_cache_geometry` (the per-cache geometry via
   `create_boot_cache`; the kmem_cache_zalloc/list_add/refcount=1
   parts are M-B.13c/out of slice). The ORDER PROGRESSION (the
   init-chain buddy-consumption facts): min_objects 16 clamped by
   max_objects → 8-192 order 0 (42/21/512/256/128/64 objects), 512
   order 1 (16), 1k order 2 (16), 2k/4k/8k order 3 (16/8/4); the min
   oo = oo_make(get_order(size), size). `setup_kmalloc_cache_index_
   table` (slab_common.c:924-957) is a NO-OP for the reference config
   (MIN_SIZE 8: all three branches empty/false — the static table
   stands). The pins K4-K9 (the type enum + the name tables + the
   flags/minalign + the index sequence + the geometry progression +
   the no-op table); 49/49 slub tests; no_std + clippy 0 (the
   assertions_on_constants lint → const-block form); buddy 118 +
   oracle 260/558 unaffected. M-B.13b's derivable surface COMPLETE —
   the init chain's bootstrap/sequence fragments need the allocation
   machinery → M-B.13c (the §3.12 refinement clause).
- **The M-B.13c design analysis (design §3.13)**: the full
   object-flow reconstruction from the frozen source (the M-B.13a
   pattern — analysis before implementation). The ALLOC flow:
   `slab_alloc_node` (slub.c:4975 — pre-hook gfp_allowed_mask/
   might_alloc/should_failslab-off → kfence-off → strict_numa-off →
   `alloc_from_pcs` 4833 FAST: trylock + `objects[main->size-1]` LIFO
   pop + `__pcs_replace_empty_main` 4720 on empty (cache_has_sheaves
   gate → spare swap → `barn_replace_empty_sheaf` 3230 full-out/
   empty-in → alloc_empty_sheaf + refill `gfp|__GFP_NOMEMALLOC|
   __GFP_NOWARN`) → NULL → `___slab_alloc` 4539 SLOW:
   `get_from_partial` → `new_slab` 3507 (GFP_RECLAIM|CONSTRAINT mask
   + the ctor/__GFP_ZERO warn) → `allocate_slab` 3447 (`flags &=
   gfp_allowed_mask; |= s->allocflags`; `alloc_gfp = (flags |
   __GFP_NOWARN | __GFP_NORETRY) & ~__GFP_NOFAIL`; DIRECT_RECLAIM &&
   order > min → `|__GFP_NOMEMALLOC & ~__GFP_RECLAIM`; the oo → s->min
   fallback + ORDER_FALLBACK; `slab->counters = 0`; objects;
   slab_cache; `account_slab` vmstat) → `alloc_slab_page` 3339 (the
   allow_spin/node branches → alloc_frozen_pages family; __SetPageSlab;
   pfmemalloc) → `alloc_from_new_slab` 4484 (take count, inuse =
   count, `build_slab_freelist` chains the rest, add_partial head;
   the trylock-fail discard path) → maybe_wipe_obj_freeptr (init_on_
   free off) → post-hook (zeroing only __GFP_ZERO). The FREE flow:
   `kmem_cache_free` 6704 (virt_to_slab; the hardening/debug branch
   DEAD) → `slab_free` → `free_to_pcs` 6096 FAST (trylock; full →
   `__pcs_replace_full_main` 5972 spare swap/barn exchange/flush;
   push tail) → `__slab_free` 5801 SLOW + `__kmem_cache_free_bulk`
   7312 (build_detached_freelist → __slab_free) + `kmem_cache_free_
   bulk`/`free_to_pcs_bulk` 6444. The SHEAF lifecycle: slab_sheaf
   (430-438 — union 16 + cache 8 + size 4 + node 4 → objects[] @ 32
   ✓ the pinned offset); slub_percpu_sheaves (440-444 — lock/main/
   spare/rcu_free); node_barn (421-428 — MAX_FULL/EMPTY_SHEAVES 10/
   10, slub.c:418-419); `init_percpu_sheaves` 7804 (per POSSIBLE cpu
   — smp=4 → 4 sheafs/cache; `!sheaf_capacity` → the shared static
   zero-size bootstrap_sheaf; else `alloc_empty_sheaf` — the sheaf
   memory KMALLOC'd (32+cap*8 ≤ 512 → kmalloc-512) → the init buddy
   consumption charged); `refill_sheaf` 2877 → `refill_objects` 7480
   (`__refill_objects_node` 7361 — get_partial_node_bulk detach →
   `get_freelist_nofreeze` 4448 (cmpxchg-detach, inuse = objects) →
   FIFO copy into the sheaf array → overflow `__slab_try_return_
   freelist` optimistic or walk-to-tail `__slab_free` → leftover
   spliced back; `__refill_objects_any` 7435 cross-node — NUMA=y but
   single node no-op + remote_node_defrag_ratio 1000/get_cycles()%
   1024 racy skip; `new_slab` loop until min); the flush family
   2918-2996 (`__sheaf_flush_main_batch` — batch min(32, size) from
   the TAIL → unlock → `__kmem_cache_free_bulk`; sheaf_flush_main/
   try_flush/unused); `early_kmem_cache_node_alloc` 7852 (the manual
   node-0 slab — "No kmalloc_node yet"); `bootstrap_cache_sheaves`
   8668; the slab_state enum (slab.h:389-394 — DOWN/PARTIAL/UP/FULL;
   the disassembly PARTIAL store; create_kmalloc_caches → UP). The
   FREELIST machinery: freelist_counters (slab.h:83-113 — freelist
   head + inuse:16/objects:15/frozen:1 + the u128 ABA form —
   system_has_freelist_aba = 64bit+cmpxchg128 RUNTIME; do_kmem_cache_
   create sets __CMPXCHG_DOUBLE — outcome-inert single-threaded,
   recorded); `__slab_update_freelist` 703 (cmpxchg fast/irq slow —
   same logical transition); slab_obj_iter 239 (RANDOM fields out) +
   `next_slab_obj` 3674 (SEQUENTIAL `setup_object(start + pos++ *
   size)`; setup_object 2796 — ctor None boot/kmalloc → identity) +
   `build_slab_freelist` 3699 (nr = objects - inuse; head first free;
   set_freepointer chain; tail NULL) + get/set_freepointer 558/569
   (object + s->offset; HARDENED off → encode/decode IDENTITY 532/
   545). The REFERENCE-CONFIG reductions (config-verified): single-
   threaded BSP (trylocks succeed; allow_spin inert; per-CPU sheaves
   exist ×4 but only BSP touched); single node (NUMA=y cross-node
   compiled-no-op); SLUB_DEBUG compiled/OFF (kmem_cache_debug false
   → the alloc_from_new_slab debug branch dead; setup_*_debug no-ops);
   FREELIST_RANDOM off; FREELIST_HARDENED off; MEMCG/KASAN/KFENCE/
   KMEMLEAK/KCSAN/DEBUG_OBJECTS/LOCKDEP/PROVE_LOCKING/DEBUG_SPINLOCK/
   FAILSLAB/PARTITION_*/SLAB_BUCKETS/INIT_ON_ALLOC/INIT_ON_FREE/DMA_
   BOUNCE unset (hooks no-op; no zeroing unless __GFP_ZERO); boot
   caches (SLAB_NO_SHEAVES → sheaf_capacity 0 → cache_has_sheaves
   false → fast paths back off → ALL their allocations slow-path —
   the 39 kmalloc-descriptor zallocs included); pfmemalloc normally
   false; SLAB_MERGE_DEFAULT=y → merging is the RUNTIME
   kmem_cache_create path (M-B.13f); the bootstrap path does NOT
   merge. The REPRESENTATION decisions (§3.13 point 8 — the pfn-level
   model extends §3.12 point 7): the slab side table [SlabEntry;
   SLAB_CAP] keyed by base pfn {allocated, base_pfn, cache_id, order,
   objects, inuse, frozen, on_partial, pfmemalloc, freelist_head:
   i32 (-1 NULL), next: [i32; MAX_OBJS_PER_SLAB]}; the freelist in
   INDEX SPACE (next[idx] = next index — the baseline stores the
   pointer inside the object at object+offset; the index space
   reproduces the observable chain ORDER exactly; freeptr_outside_
   object handled identically); MAX_OBJS_PER_SLAB 512 (the kmalloc-8
   order-0 bound 4096/8 — calculate_order never higher-orders small
   objects; consumer geometries M-B.13f re-verify; fail-loud
   overflow); the object identity = (base_pfn << PAGE_SHIFT) + idx ×
   stride (u64 — the differential's comparison; sheaf objects[] =
   [u64; SHEAF_CAP] addresses); the cache registry [KmemCache;
   CACHE_CAP] + cache_id (the slab_cache pointer counterpart); the
   sheaf storage (per cache: possible-CPU sheafs + spare/rcu_free;
   SHEAF_CAP 64 — cap max 60; fail-loud; the sheaf memory's kmalloc
   consumption CHARGED to buddy); the barn/node fixed lists
   (fail-loud bounds); NO locks (BSP — outcome-equivalent); the vmstat
   deltas tracked (NR_SLAB_RECLAIMABLE/UNRECLAIMABLE per
   cache_vmstat_idx — observable via post-init meminfo, M-B.13e);
   rcu_free/call_rcu DEFERRED with tracking (M-B.13f decides). The
   DECOMPOSITION (§3.13 point 9): c.1 the slab allocation core (side
   table + addressing + alloc_slab_page→buddy + allocate_slab +
   freelist build + alloc_from_new_slab + __free_slab) → c.2 the
   sheaf layer + alloc path (sheaf structs + per-CPU + barn + node
   lists + init_percpu_sheaves + alloc_from_pcs + replace_empty_main
   + refill + get_from_partial + slab_alloc_node/___slab_alloc +
   alloc_empty_sheaf kmalloc charging + early_kmem_cache_node_alloc)
   → c.3 the free path (kmem_cache_free + virt_to_slab + slab_free +
   free_to_pcs + can_free_to_pcs + replace_full_main + install_empty
   + flush family + free_bulk + build_detached_freelist + __slab_free
   transitions + try_return_freelist) → c.4 the init-chain wiring
   (bootstrap + bootstrap_cache_sheaves + bootstrap_kmalloc_sheaves +
   create_kmalloc_caches zallocs + kmem_cache_init assembly + slab_
   state transitions + banner point). The 14 open items (§3.13 point
   10) recorded for the subunit source reads. 49/49 slub tests +
   buddy 118 + oracle 260/558 unaffected (analysis-only unit).
- **M-B.13c.1 — the slab allocation core (src/gfp.rs + src/slab.rs —
   M-B.13c continued)**: the first implementation subunit of the sheaf
   era. `src/gfp.rs` — the FULL GFP bit set (the reference-config
   contiguous enum gfp_types.h:26-59 — KASAN_HW_TAGS/LOCKDEP unset:
   DMA 0x1 / HIGHMEM 0x2 / DMA32 0x4 / MOVABLE 0x8 / RECLAIMABLE 0x10 /
   HIGH 0x20 / IO 0x40 / FS 0x80 / ZERO 0x100 / DIRECT_RECLAIM 0x400 /
   KSWAPD 0x800 / WRITE 0x1000 / NOWARN 0x2000 / RETRY_MAYFAIL 0x4000 /
   NOFAIL 0x8000 / NORETRY 0x10000 / MEMALLOC 0x20000 / COMP 0x40000 /
   NOMEMALLOC 0x80000 / HARDWALL 0x100000 / THISNODE 0x200000 /
   ACCOUNT 0x400000 / ZEROTAGS 0x800000 / LAST_BIT 24) + the
   composites (GFP_RECLAIM 0xC00; GFP_BITS_MASK 0xFFFFFF) +
   **GFP_BOOT_MASK 0xFFF33F** (mm/internal.h:153 — BITS_MASK &
   ~(RECLAIM|IO|FS)) + **GFP_ALLOWED_MASK_BOOT** — the gfp_allowed_mask
   value DURING THE SLICE'S INIT WINDOW (page_alloc.c:210 init =
   GFP_BOOT_MASK; the kernel_init_freeable opening main.c:1662 =
   __GFP_BITS_MASK is AFTER mm_core_init main.c:1062 → mm_init →
   kmem_cache_init mm_init.c:2670 — the DIRECT_RECLAIM branch of
   allocate_slab therefore NEVER fires during the slice's window;
   recorded). cache.rs re-exports the four allocflags constants from
   gfp.rs (single source; the pre-gfp public path kept) + KmemCache
   gained new_zero()/Default (the registry storage). `src/slab.rs` —
   the pfn-level slab model (§3.13 point 8): **SlabTable**
   ([SlabEntry; SLAB_CAP=128] keyed by base pfn — tombstone slot
   discipline; the node lists reference the STABLE pfns; fail-loud:
   SlabTableOverflow/DuplicatePfn/ObjectsOverflow/SlabNotFound) +
   **SlabEntry** {allocated, base_pfn, cache_id, order, objects, inuse,
   frozen (always false — the baseline sets it only on the debug
   consistency-failure path slub.c:1786), on_partial, pfmemalloc,
   freelist_head: i32 (-1 NULL), next: [i32; MAX_OBJS_PER_SLAB=512]} —
   the index-space freelist (the baseline stores the next pointer inside
   the object at object+offset; the index space reproduces the observable
   chain ORDER exactly; the 512 bound = kmalloc-8 order-0 4096/8 —
   calculate_order never higher-orders small objects; consumer geometries
   M-B.13f re-verify; fail-loud) + **object addressing** (slab_address =
   base_pfn << PAGE_SHIFT — slab.h:193 folio_address; object_address =
   base + idx×stride — the next_slab_obj layout; object_index the
   fail-loud inverse) + **CacheRegistry** ([KmemCache; CACHE_CAP=64] +
   cache_id — the slab_cache pointer counterpart; CacheIdOutOfRange/
   CacheRegistryOverflow fail-loud) + **NodeLists** (the partial list
   ADD_TO_HEAD — NODE_LIST_CAP 64; inc/dec_slabs — the SLUB_DEBUG=y
   COMPILED variant slub.c:1711-1722: nr_slabs/total_objects) +
   **SlabVmstat** (RECLAIMABLE_B/UNRECLAIMABLE_B — cache_vmstat_idx
   slab.h:854; account/unaccount ±(PAGE_SIZE << order)) + **the
   freelist machinery** (SlabObjIter — pos/start, the RANDOM fields
   compiled out; build_slab_freelist — nr = objects - inuse, head = the
   first free, the chain, the tail NULL; get/set_freepointer — the
   identity encode/decode (HARDENED off); freelist_detach =
   get_freelist_nofreeze slub.c:4448 — the whole-chain detach, inuse =
   objects, count = objects - inuse) + **alloc_slab_page → buddy**
   (slub.c:3339 — the branch record: !allow_spin → gfp 0 NOLOCK /
   NUMA_NO_NODE → alloc_frozen_pages (mempolicy.c:2554 — the canonical
   walk) / node → __alloc_frozen_pages — all outcome-equivalent single
   node, NOLOCK unused by the slice's flows; the model:
   get_page_from_freelist(zonelist, order, 0, prepare_alloc_context(gfp))
   — the alloc_flags 0 (no ALLOC_NOFRAGMENT from the slab path); the
   node boundary fail-loud outside {NUMA_NO_NODE, 0}) + **allocate_slab**
   (slub.c:3447-3505 — flags &= gfp_allowed_mask | allocflags; alloc_gfp
   = (|NOWARN|NORETRY) & ~NOFAIL; the DIRECT_RECLAIM && order>min branch
   (never fires under the boot mask — modeled faithfully); the oo → s->min
   order fallback with alloc_gfp = flags (the COMPOSED flags); counters =
   0 / objects = oo_objects(oo) / slab_cache = cache_id; account_slab —
   memcg off → vmstat only; the kasan/debug/obj_exts no-ops recorded) +
   **alloc_from_new_slab** (slub.c:4484-4529 — the partial decision
   (count >= objects → full, not partial), the take loop, inuse = count,
   build_slab_freelist (the iterator shared — pos = inuse), add_partial +
   on_partial (the trylock-discard path DEAD single-threaded — recorded),
   inc_slabs) + **free_slab** (__free_slab slub.c:3522-3537 — the vmstat
   unaccount + free_page(base_pfn, order, false) (the W-convention
   lru_marked = false — the slab page was never on LRU) + the entry
   clear; mm_account_reclaimed_pages boot no-op (reclaim_state NULL —
   swap.h:163) recorded). The pins: G1-G2 (the bit positions + the
   composites/masks/boot-window + the cache re-export identity) + A1
   (the addressing + the fail-loud inverse) + S1-S3 (the side table
   insert/find/tombstone-reuse/capacity/duplicate/objects-bound + the
   freelist ops + detach + the address lookup) + R1 (the registry) + N1
   (the lists head-order/remove/counters/capacity) + V1 (the vmstat
   deltas) + AL1 (the exact-order alloc — the gfp composition decode
   mt 0/zone Normal; the o2 seed; the entry state; the vmstat +16384) +
   AL2 (the order fallback — the o2 fail → min o0; the head pfn; the
   vmstat +4096) + AL3 (the exhaustion — Ok(None), no account) + F1
   (the iter sequential + the build chain 3→...→15→NULL + the nr=0
   shape) + F2 (alloc_from_new_slab — count 1/full/clamped shapes; the
   partial/counter effects) + FR1 (the alloc→free round trip — the block
   back on the buddy list, the pcp drained, the entry cleared, the vmstat
   net-zero) + X1 (the alloc-flags helper + the page branch + the node
   boundary); 16 new pins; 65/65 slub total. A1 caught one
   hand-derivation arithmetic slip (0x1000 << 12 = 0x1000000 not
   0x10000000 — the mirror right, the pin corrected); the insert
   count-increment bug (append path) caught by S1 pre-run. no_std build
   + clippy 0 (the doc_lazy_continuation + new_without_default +
   manual_is_multiple_of lints fixed); buddy 118 + oracle buddy-alloc
   260 / buddy-free 558 unaffected; payload unchanged → boot matrix
   N/A.
- **M-B.13c.2 — the sheaf layer + the alloc path + the free core
   (src/sheaf.rs — M-B.13c continued)**: the second implementation
   subunit of the sheaf era — the full object-flow machinery. The
   DECOMPOSITION REFINEMENT (source-analysis-derived, recorded): the
   c.2/c.3 leaf dependency is CIRCULAR — the alloc path's refill-
   failure flush calls __kmem_cache_free_bulk/__slab_free (the free
   core) while the free path's __pcs_install_empty_sheaf calls
   alloc_empty_sheaf/refill_sheaf (the alloc side) — a unit must be
   dependency-closed to compile and test. The resolution: **c.2 = the
   sheaf layer + the alloc path + the FREE CORE the alloc path calls**;
   **c.3 = the pcs-level free path** (kmem_cache_free entry +
   slab_free/free_to_pcs/can_free_to_pcs + __pcs_replace_full_main +
   __pcs_install_empty_sheaf + the flush family + the bulk-free
   entries). The dependency order holds both ways (c.3's install/
   replace call c.2's alloc_empty_sheaf/refill_sheaf/barn; c.2's flush
   calls only the free core). LANDED (src/sheaf.rs): **the constants**
   (NR_POSSIBLE_CPUS 4 — the golden smp profile, CPUs=4 banner;
   SHEAF_CAP 64 — the init-profile max capacity 60 + the consumer
   re-verify M-B.13f; SHEAF_POOL_CAP 320 — the init high-water + the
   c.4 re-verify; MAX_FULL_SHEAVES/MAX_EMPTY_SHEAVES 10/10 —
   slub.c:418-419; SHEAF_NONE u32::MAX / SHEAF_BOOTSTRAP u32::MAX-1 —
   the NULL-pointer + the static bootstrap sheaf sentinels (slub.c:
   7805); KMALLOC_CACHE_MISSING; the SLAB_ALLOC_NEW_SLAB/NO_RECURSE/
   NO_OBJ_EXT set (slab.h:23-25); GFP_RECLAIM_MASK (internal.h:146-
   149 — NOLOCKDEP 0, LOCKDEP off) + GFP_CONSTRAINT_MASK (:155) +
   GFP_SLAB_BUG_MASK (:158 — the new_slab fail-loud boundary) +
   OBJCGS_CLEAR_MASK (slub.c:2082-2085 — DMA|RECLAIMABLE|ACCOUNT|
   NOFAIL|THISNODE|COMP); GFP_KERNEL 0xCC0 + GFP_NOWAIT 0x2800;
   NUMA_MEM_ID ≡ 0; BSP_CPU 0; REFILL_ENOMEM -1). **The sheaf
   structures**: Sheaf (the pool slot — the union members mapped: the
   barn_list → the barn arrays; the prefilled capacity → structural
   fidelity only; the rcu_head/llnode → out of slice) + SheafPool
   ([Sheaf; 320] — the slot abstraction of the kmalloc'd sheaf memory
   — the charging path is the observable accounting; the __GFP_ZERO →
   the zero-by-construction; the release re-zero — the model hygiene
   recorded) + PerCpuSheaves {main, spare, rcu_free} (the local_
   trylock discipline outcome-inert single-threaded — recorded; the
   SHEAF_NONE default fails loud on a premature dereference — the
   init discipline) + CacheSheaves (the percpu ×4) + Barn (the array
   TAIL = the list HEAD — the LIFO discipline of the list_add/
   list_first_entry pair; the allocated flag = the barn-NULL back-off
   state — the c.4 bootstrap) + the barn helpers (get_empty/put_empty/
   put_full/replace_empty — slub.c:3142-3256; the put-cap fail-loud
   where the baseline ignores the limit — recorded). **The kmalloc
   charging**: KmallocSheafMaps ([type][idx] → cache_id — the c.4
   population) + kmalloc_type_decode (slab.h:753-785 — DMA priority /
   RECLAIMABLE / else NORMAL — MEMCG off; the NO_OBJ_EXT + token
   branches recorded dead) + kmalloc_index_decode (slab.h:431-449 —
   ≤192 → the size-index table; else fls(size-1)) + kmalloc_charge
   (__do_kmalloc_node slub.c:5475-5499 — the >8192 large-path +
   0-size ZERO_SIZE_PTR fail-loud boundaries — recorded; the recursion
   into slab_alloc_node with the alloc_flags flow). **The sheaf alloc/
   free**: init_percpu_sheaves (slub.c:7804-7840 — the bootstrap
   sentinel ×possible-cpus for capacity-0 + the GFP_KERNEL charging
   sheafs; the -ENOMEM → SheafBootstrapFailed recorded unreachable) +
   __alloc_empty_sheaf (slub.c:2808-2831 — the NO_RECURSE for
   SLAB_KMALLOC + the struct_size 32+cap×8 charging + the pool slot)
   + alloc_empty_sheaf (slub.c:2833-2841 — the NO_RECURSE guard +
   the OBJCGS strip) + free_empty_sheaf (the pool release) +
   sheaf_flush_unused (slub.c:2984-2993 — the size-0 no-op + the bulk
   flush; the refill-failure reachability recorded: fires only on
   new_slab failure — outside the golden window — modeled faithfully
   anyway). **The free core**: DetachedFreelist (the take-order index
   chain — head = chain[len-1], tail = chain[0] — the index-space
   materialization of the in-object next-pointer writes, §3.13 point 8
   applied to the free side) + build_detached_freelist (slub.c:7248-
   7310 — the tail-first take + the slab grouping + the look-ahead-3
   break + the compaction swap — the faithful array-order reproduction)
   + __slab_free (slub.c:5801-5905 — the was_full/partial-non-empty/
   slab_empty state machine + the head-first chain merge + the
   discard_slab (dec_slabs + free_slab — the buddy return + the entry
   clear + the vmstat) + the slab_nid ≡ 0 + the cmpxchg retry dead
   single-threaded) + __slab_try_return_freelist (slub.c:5764-5799 —
   the freelist-NULL gate always passes post-detach single-threaded →
   the __slab_free fallback DEAD — recorded) + __kmem_cache_free_bulk
   (slub.c:7312-7330 — the do/while group loop; the !df.slab/kfence
   branches dead — recorded). **The alloc path**: get_partial_node_
   bulk (slub.c:3820-3887 — the HEAD-order scan + the min/max breaks
   — the FIRST break UNREACHABLE with min == max (the collection breaks
   at total >= max after each collect) — recorded + the mismatch flush
   dead (pfmemalloc_match ≡ true) + the prefix detach =
   list_bulk_move_tail) + get_from_partial_node (slub.c:3890-3949 —
   the HEAD slab single-object take + the remove_partial on exhaustion
   + the on-partial ⟹ non-NULL freelist invariant fail-loud) +
   get_from_partial (slub.c:4031-4045 — the searchnode + the THISNODE
   early return; get_from_any_partial ≡ None single-node — the node-0
   partial already searched + the defrag gate — recorded) +
   refill_sheaf (slub.c:2874-2899 — to_fill = the CACHE sheaf_capacity
   − size; the scratch-buffer copy — the borrow escape recorded; the
   -ENOMEM → REFILL_ENOMEM sentinel) + __refill_objects_node
   (slub.c:7361-7430 — the collection loop + the whole-chain detach +
   the FIFO copy → LIFO pop + the try_return leftover + the splice
   tail TAIL + the maybe_wipe no-op) + refill_objects (slub.c:7494-
   7527 — the node attempt + the any ≡ 0 + the new_slab loop) +
   alloc_from_pcs (slub.c:4833-4881 — the node boundary + the
   bootstrap size-0 special case + the LIFO pop + the main re-read
   after the replace) + __pcs_replace_empty_main (slub.c:4720-4832 —
   the full 11-step flow: the cache_has_sheaves gate / the spare swap
   / the barn-NULL back-off / the barn exchange / the empty
   acquisition / the !allow_spin back-off / the charging alloc / the
   refill + the flush-failure path / the install — the dead branches
   (main->size != 0, the relock failure, the barn_put) recorded with
   the code shape modeled) + new_slab (slub.c:3509-3519 — the bug-mask
   fail-loud + the ctor WARN dead + the RECLAIM|CONSTRAINT mask) +
   ___slab_alloc (slub.c:4539-4608 — the trynode composition + the
   partial → new_slab → count-1-take loop + the trylock-discard dead +
   the slab_out_of_memory recorded — the OOM dump side effects out of
   model scope, the None outcome faithful) + slab_alloc_node
   (slub.c:4975-5003 — the pre-hook gfp_allowed_mask + the kfence/
   strict-numa/wipe recorded dead + the post-hook zeroing decision
   (init = gfp & __GFP_ZERO — INIT_ON_ALLOC off; zero_size =
   object_size) — the object-memory boundary recorded: the model
   computes the decision; the consumers materialize the memory —
   M-B.13f) + kmem_cache_alloc (slub.c:5005-5019) + **the SlubState
   umbrella** (the c.1 core + the sheaf pool + the kmalloc maps +
   gfp_allowed_mask = GFP_ALLOWED_MASK_BOOT + the per-cache arrays
   [NodeLists; 64]/[Barn; 64]/[CacheSheaves; 64] parallel to the
   registry ids — the per-cache node organization per §3.13; the
   early_kmem_cache_node_alloc/init_kmem_cache_nodes refinement: the
   c.4 init-chain wiring). **The c.1 extensions** (additive): the
   SlabError variants (SheafPoolOverflow/SheafCapacityTooLarge/
   SheafIdInvalid/KmallocCacheMissing/KmallocChargeTooLarge/
   KmallocChargeZero/SlabBugFlags/SheafBootstrapFailed/InuseUnderflow/
   BarnOverflow — 10 new fail-loud) + NodeLists::add_partial_tail
   (the __add_partial TAIL mode) + NodeLists::detach_partial_prefix
   (the list_bulk_move_tail collection move). **cache.rs**: KmemCache
   gained Copy (the geometry snapshot escape — the charging recursion
   &mut state) + the min_partial field + calculate_min_partial
   (slub.c:8858-8862 — max(MIN_PARTIAL 5, min(MAX_PARTIAL 10, ilog2
   (size)/2)) — the do_kmem_cache_create computation; the c.4 wires
   the call). The pins: SH1 (the pool slots/zero-init/release/stale/
   cap/overflow + the barn LIFO/replace/caps) + SH2 (the type × index
   decode tables + the mask constants + the charging boundaries) +
   SH3 (the charging recursion — the B bootstrap gate → new_slab →
   the partial takes + the NO_RECURSE self-recursion via the slow
   path) + SH4 (init_percpu_sheaves — the 4 charging sheafs + the B
   slab state) + SH5 (the alloc entry — the slow-path install + the
   LIFO pops + the refill FIFO/try_return + the spare/main exchange +
   the buddy consumption) + SH6 (the refill collection — the min/max
   break + the multi-slab ordering + the try_return + the partial
   TAIL states + the to_fill source) + SH7 (the partial take chain +
   the remove_partial + the node boundary) + SH8 (the free core —
   the build grouping/skip/keep/swap/look-ahead + the was_full TAIL
   add + the partial non-empty no-op + the try_return gate/TRUE path
   + the slab_empty stays/discard + the vmstat/counters) + SH9 (the
   min_partial table) + SH10 (the new_slab mask + the bug flags +
   the node boundary) + SH11 (the sheaf flush + the multi-group bulk)
   + SH12 (the replace unit flows — the gates/spare swap/barn
   exchange); 12 new pins; 77/77 slub total. The in-session
   derivations caught: the SH8 build-scan slip (the scan continues to
   p[0] — the match after the skip → keep + swap — the pin corrected,
   the mirror right), the SH6 to_fill source (the CACHE sheaf_capacity
   — not the sheaf struct field — the pin corrected), the SH8
   buddy-list state (the seeded-unallocated blocks remain), and the
   alloc_from_pcs bootstrap-sentinel dereference bug (the MIRROR fixed
   — the size-0 special case before the pool get). no_std build +
   clippy 0; buddy 118 + oracle buddy-alloc 260 / buddy-free 558
   unaffected; payload unchanged → boot matrix N/A.
- **M-B.13c.3 — the pcs-level free path (src/free.rs — M-B.13c
   continued)**: the third implementation subunit of the sheaf era —
   the single-object free flow + the replace-full family + the main
   flush family (the c.2 refinement's dependency-closed remainder).
   LANDED (src/free.rs): **can_free_to_pcs** (slub.c:6319-6368 — the
   single-node node check ≡ passes (slab_nid ≡ 0 == numa_mem_id; the
   memoryless-node branch — no memoryless nodes in the slice —
   recorded); the result = !pfmemalloc — the slab pfmemalloc state
   false in the flow). **free_to_pcs** (slub.c:6096-6118 — the
   trylock dead single-threaded; the BSP pcs; the full gate
   (main->size == sheaf_capacity) → __pcs_replace_full_main (failure →
   false); the LIFO push (objects[size++] — the alloc pops from the
   tail); the bootstrap main size-0 special case (the c.2 convention —
   the capacity-0 caches: 0 == 0 → the replace → the gate → None →
   false — the slow path — faithful); the main RE-READ after the
   replace; the push-bound fail-loud (SheafPushOverflow — the baseline
   array-overflow UB — the replace-success invariant guarantees the
   space). **__pcs_replace_full_main** (slub.c:5965-6089 — the
   `restart:` loop: the cache_has_sheaves gate / the barn-NULL gate /
   the spare-NONE barn-get-empty (spare = main; main = empty) / the
   spare-size-gate swap / barn_replace_full_sheaf (the Empty exchange
   → main = empty; the E2BIG+allow_spin spare-flush path (to_flush =
   spare; flush; install) / the E2BIG+!allow_spin + ENOMEM →
   alloc_empty); alloc_empty: the !allow_spin back-off ("alloc_empty_
   sheaf doesn't support !allow_spin"); alloc_empty_sheaf(s,
   __GFP_NOWARN, DEFAULT) ("Don't wake up kswapd, it will cause
   deadlock under pi_lock"); the failure → sheaf_try_flush_main (false
   → None) + the restart guard (main->size == capacity → restart —
   the preemption/migration guard — dead single-threaded: the
   try-flush emptied main — the loop shape modeled); got_empty →
   __pcs_install_empty_sheaf; the put_fail stat dead (the flag
   dropped — the stat was its only consumer). **__pcs_install_empty_
   sheaf** (slub.c:5925-5959 — the 4 branches: the expected !spare
   (spare = main; main = empty) / the main-has-space barn_put_empty /
   the spare-has-space swap + barn_put_empty / the barn_replace_full
   -ENOMEM completion (barn_put_full(main); main = empty)). **The
   flush family** (slub.c:2905-2982): __sheaf_flush_main_batch
   (batch = min(PCS_BATCH_MAX 32, main->size); size -= batch; the
   TAIL batch copy objects[remaining..remaining+batch] — the LIFO
   order: the last-allocated flush first; __kmem_cache_free_bulk
   outside the lock; remaining) + sheaf_flush_main (the lock → batch
   → loop — the in-slice caller NONE (the baseline's caller
   __pcs_flush_all_cpu — the cpu-hotremove teardown, out of slice —
   recorded; the mechanism modeled)) + sheaf_try_flush_main (the
   trylock failure branch dead; ret = true hoisted — the baseline's
   first-iteration assignment — semantically identical; the empty-main
   → true ret semantics — the caller's contract — faithful).
   **slab_free** (slub.c:6591-6605 — the hooks dead/≡true (slab_free_
   hook ≡ true — the kfence/kasan/rcu-debug branches dead; init =
   slab_want_init_on_free = false); can_free_to_pcs && free_to_pcs
   (true) → return; else __slab_free (the single-object chain — head =
   tail = object, cnt 1 — the c.2 free core) + the FREE_SLOWPATH stat
   dead). **kmem_cache_free** (slub.c:6704-6725 — virt_to_slab (the
   c.2 helper — pub); the FREELIST_HARDENED/CONSISTENCY_CHECKS guard
   dead (config off + debug off) → the model's cache-match discipline
   fail-loud (ObjectCacheMismatch — the baseline trusts the caller — a
   mismatched free is a model violation — recorded); the trace dead).
   **Barn::replace_full_sheaf** (slub.c:3259-3295 — the racy gates:
   nr_full >= MAX_FULL → E2Big ("we don't repeat this check under
   barn->lock as it's not critical"); !nr_empty → Enomem; the trylock
   dead; the locked recheck dead single-threaded; the HEAD empty take +
   the full HEAD push + the counter exchange; the BarnReplaceResult
   enum — the errno-value discipline recorded at REFILL_ENOMEM) +
   **sheaf.rs extensions**: virt_to_slab/cache_snapshot pub (the c.3
   use) + the 2 new SlabError variants (SheafPushOverflow/
   ObjectCacheMismatch). **DEFERRED (recorded — the consumer/
   out-of-slice inventory)**: the bulk family (kmem_cache_free_bulk/
   slab_free_bulk/slab_free_freelist_hook/free_to_pcs_bulk/
   __free_to_pcs_batch + the bulk ALLOC side alloc_from_pcs_bulk/
   __kmem_cache_alloc_bulk — the consumer-facing batch APIs —
   M-B.13f sequencing); kfree_nolock (slub.c:6935-6960 — the NOLOCK
   free path — the defer_free list; the kmalloc_nolock consumer — out
   of slice); __pcs_flush_all_cpu/the cpu-hotremove sheaf teardown
   (slub.c:3076+); the rcu sheaf batching (rcu_free_sheaf — the rcu
   subsystem; rcu_free stays SHEAF_NONE); slab_ksize/__ksize (the
   size-query APIs — the consumer surface, M-B.13f). The pins: SF1
   (can_free_to_pcs the pfmemalloc gate + free_to_pcs the LIFO push
   sequence + the full gate + the bootstrap size-0 + the init guard) +
   SF2 (__pcs_install_empty_sheaf the 4 branches) + SF3
   (__pcs_replace_full_main — the 2 gates + the 5 flows: barn-get/
   barn-exchange/charging-install/!allow_spin-back-off/E2BIG-spare-
   flush with the real-object S901 accounting) + SF4 (slab_free +
   kmem_cache_free — the fast path (the slab untouched — the sheaf-
   held inuse accounting) + the slow path 1 (pfmemalloc → __slab_free
   the chain merge) + the slow path 2 (the barn-NULL back-off → the
   arbitrary main objects never flushed) + the guards (the cache
   mismatch + the not-in-slab)) + SF5 (the flush family — the batch-32
   TAIL order + the 2-batch chain-merge accounting + the try_flush ret
   semantics + the non-empty case) + SF6 (the try_flush path in
   replace_full — the charging failure (no buddy) → the main flush →
   the restart guard → Some; the spare untouched; the barn unchanged)
   + SF7 (barn_replace_full units — the LIFO/E2BIG/ENOMEM); 7 new
   pins; 84/84 slub total. The in-session derivations caught: the SF1
   push-count off-by-one (the pin corrected), the SF5 chain-merge
   internal links (next[8] = 9 — the tail 39 → the old head 40 — the
   pin corrected), the SF3 flow-2 spare-full precondition + the
   flow-5 dummy count (the barn cap 10 — the pin corrected), the SF4
   slow-path-2 redesign (the barn-NULL back-off — the arbitrary main
   objects never flushed — the derivation corrected). no_std build +
   clippy 0; buddy 118 + oracle buddy-alloc 260 / buddy-free 558
   unaffected; payload unchanged → boot matrix N/A.
- **M-B.13c.4 — the init-chain wiring (src/init_chain.rs — M-B.13c
   completed)**: the fourth implementation subunit of the sheaf era —
   the `kmem_cache_init` assembly (slub.c:8741-8803) that wires the
   slab era into service. LANDED: **desc_zalloc** (the
   `kmem_cache_zalloc(kmem_cache, GFP_NOWAIT)` counterpart — the
   descriptor object consumption from the kmem_cache global; the
   address discarded — the identity = the registry id — recorded; the
   ZallocOom NULL signal). **do_kmem_cache_create_tail** (slub.c:
   8814-8901 — the M-B.13b geometry's remainder: min_partial
   (:8861-8862) + init_kmem_cache_nodes (:8880 — false → NodeInitFailed
   → -EINVAL) + init_percpu_sheaves (:8888 — the error → -ENOMEM); the
   dead branches recorded: disable_higher_order_debug/freelist_aba/
   random_seq/SLUB_STATS/sysfs-gate). **init_kmem_cache_nodes** (slub.
   c:7930-7966 — the DOWN branch: early_kmem_cache_node_alloc; the
   PARTIAL/UP branch: the node struct from the kmem_cache_node global
   (the !n collapse → false — recorded); the barn gate (:7951-7952 —
   DOWN/capacity-0 → true — the within-window caches all take this
   exit; the FULL-state barn loop (:7954-7964 — the M-B.13f consumers)
   modeled faithfully). **early_kmem_cache_node_alloc** (slub.c:7857-
   7894 — the self-hosted bootstrap: the BUG_ON floor + the new_slab
   (the BUG_ON(!slab) panic mirror) + obj0 (the node struct — set_
   freepointer NULL + inuse 1 + build_slab_freelist obj1..63) +
   inc_slabs_node(slab->objects) + __add_partial(ADD_TO_HEAD)).
   **bootstrap** (slub.c:8644-8666 — the descriptor MOVE: the zalloc
   (the faithful-NULL panic — the memcpy-to-NULL oops equivalent) +
   the whole-descriptor memcpy + the state move (node_lists/cache_
   sheaves/barns: static → new; the static slot resets — the dead
   struct — recorded) + the partial-slab RE-PARENT (cache_id static →
   new) + the list_add ≡ registry membership). **create_kmalloc_cache/
   new_kmalloc_cache/create_kmalloc_caches** (slab_common.c:743-755/
   971-1030/1036-1067 — the 39 caches type-major (KMALLOC_CREATE_
   INDEXES × ALL_KMALLOC_TYPES) + the map guard + the UP transition
   (:1060); the dead branches recorded: MEMCG/OBJ_EXT/minalign-reindex/
   alias-copy/SLAB_BUCKETS/PARTITION_RANDOM). **bootstrap_cache_sheaves
   /bootstrap_kmalloc_sheaves** (slub.c:8672-8733 — the capacity
   (calculate_sheaf_capacity — the bucket rounding 26→28) + the barn
   charging (NODE_BARN_SIZE 56 → kmalloc-64; the OOM panic mirror) +
   the per-CPU mains (__alloc_empty_sheaf — the explicit capacity; the
   charging runs with sheaf_capacity == 0 — the capacity assigned
   LAST — :8716) + the gate walk (the idx 0 MISSING skip + the
   cache_has_sheaves double-bootstrap prevention)). **kmem_cache_init**
   (the assembly: the statics → the globals → the two create_boot_cache
   + tails (the DOWN self-hosted + the PARTIAL node-struct) → the
   bootstraps ×2 (the globals update between) → create_kmalloc_caches
   → bootstrap_kmalloc_sheaves → the banner (write_slub_banner — the
   golden line)). The SlubState extensions (slab_state — the DOWN/
   PARTIAL/UP/FULL enum (slab.h:389-394; FULL only via slab_late_init
   — out of slice) + kmem_cache_id/kmem_cache_node_id — the CACHE_NONE
   sentinel) + the 2 new SlabError variants (NodeInitFailed/ZallocOom).
   The DEAD/OUT-OF-SLICE inventory recorded at the module header (the
   prologue stubs + the notifier registrations + the sysfs/kset era +
   the SLAB_BUCKETS/PARTITION_RANDOM/MEMCG/HARDENED_USERCOPY/SLUB_STATS
   config facts). **THE MIRROR BUG CAUGHT IN-SESSION**: the
   refill_objects new_slab loop (sheaf.rs) lacked the success exit —
   the baseline `if (refilled < min) goto new_slab` falls through to
   `out:` on success (slub.c:7519-7522); the mirror looped without the
   break — the first underfill refill (the NORMAL idx7 replace-refill:
   the node refill 58 < 60 → the new_slab loop) exercised it (the
   extra-slab drain + the buddy exhaustion); FIXED (the success
   break; the c.2 SH pins never hit the underfill path — latent). The
   consumption profile (the ic6 derivation — the charging targets: ALL
   the barn/sheaf charging runs with GFP_KERNEL — no DMA/RECLAIM bits
   → the NORMAL kmalloc caches for all three types): 9 o0 blocks (the
   kn/kc1-3/k64_N×2 (the replace-refill's new_slab take)/k256_N×2/
   k128_N) + 6 o1 (the k512_N S1-S6 — the fills 16×5 + 5 — the replace
   mem shifts S6 to 5); the 15 slabs (the inuse 41/16/16/9/64/2/16/24/
   8 + the k512 16×5+5); the 157 pool sheafs (156 mains + the 1
   replace; the k64 cpu0 main size 3 = the refill 60 - the 57 pops +
   the spare = the original main); the 39 barns (all empty — the
   no-free window); the vmstat 86016 unreclaimable (the RECLAIM caches
   get NO slabs — the charging ≡ NORMAL). The pins: IC1 (the early
   alloc — the self-hosted bootstrap accounting) + IC2 (the node
   branches + the barn gate) + IC3 (the bootstrap — both shapes: the
   zalloc-new-slab re-parent + the pre-existing-slab re-parent with the
   foreign zalloc slab NOT re-parented) + IC4 (the desc_zalloc + the
   tail + the CACHE_NONE guard) + IC5 (the registry — the 43 ids + the
   geometry spot checks + the maps + the globals + the UP) + IC6 (the
   consumption profile — the 15 slabs + the buddy drained + the
   vmstat) + IC7 (the sheaf/barn profile — the 157 pool + the k64
   main/spare + the capacity classes 85/24/24/24) + IC8 (the banner
   golden line + the zalloc-OOM panic + the node-init -EINVAL panic +
   the SheafBootstrapFailed -ENOMEM surface) + IC9 (the map guard +
   the capacity-0 exit + the KmallocCacheMissing Err propagation); 12
   new pins; 96/96 slub total. The in-session derivations caught: the
   refill_objects success-exit (the MIRROR bug — fixed), the ic9
   seed-order swap (the early alloc takes the HEAD — the kn 1000/kc
   1001 — the pin corrected), the ic7 dead-static-slot assertion (the
   reset slots — SHEAF_NONE — the pin corrected), the manual-setup
   init_percpu_sheaves requirement (the SHEAF_NONE main fail-loud
   guard — the pins corrected). The harness stack artifact (the
   SlubState ~470KB + the deep chain frames exceed the default test
   stack — the worker-thread spawn (8MB) + the boxed return — NOT a
   baseline behavior point; the payload stack measurement is M-B.13e —
   recorded). no_std build + clippy 0; buddy 118 + oracle buddy-alloc
   260 / buddy-free 558 unaffected; payload unchanged → boot matrix
   N/A.
- **M-B.13d — the SLUB oracle differential: DESIGN ANALYSIS (design
   §3.14)**: the M-B.11b/c-c + M-B.12c C-oracle pattern applied to the
   slab era. LANDED (design §3.14 — the analysis; the harness build
   pending): the differential surface (the slab-allocator observable
   state — the registry/slab-table/node-lists/sheaf-pool/barns/op
   results + the init consumption profile); the fragment inventory
   (~55-65 functions — the geometry/init/slab-core/alloc/free groups —
   the buddy scale); the coupling/stub strategy (struct-slab pfn table /
   per-cpu single-BSP / outcome-inert locks / list.h / vmstat / gfp /
   the dead config paths via the IS_ENABLED pin set — the provenance
   discipline); THE CRUX buddy-backend decision (a deterministic FIFO
   stub aligned with the seed corpus — the buddy fidelity covered by
   the buddy oracle + the c.1-c.4 pins; the SLUB oracle focuses on the
   slab logic; the pfn sequence aligns → the object addresses align);
   the scenario corpus (the S/B/C/I/A/F/X record grammar); the dump
   format (the K/L/N/H/R/O/V/Q record families — byte-comparable); the
   decomposition (d.1 the harness infrastructure + the init-chain
   consumption-profile family — the anchor; d.2 the alloc/free
   families; d.3 the stress + edge corpus); the 10 open items (resolve
   per subunit — recorded, NOT user questions). The harness BUILD is
   the next dependency-ready task (d.1).
- **M-B.13d.1 — the SLUB oracle fragment extractor (d.1 extraction
   layer)**: `tools/oracle/slub-init/generate_oracle.py` LANDED +
   VERIFIED — the 34-fragment init-chain set extracted verbatim from
   the FROZEN tree (anchor + brace-balance; `out/provenance.json`
   records each fragment's source line range + sha256; the IS_ENABLED
   pin set CONFIG_MEMCG/SLAB_BUCKETS/SLAB_OBJ_EXT/SLUB_TINY=0 +
   ZONE_DMA=1 asserted against the reference .config). **MATERIAL
   CORRECTION**: the reference config is CONFIG_SLUB_DEBUG=**y** (NOT
   unset as earlier recorded — verified directly against the .config).
   The Rust mirror was ALREADY correct: `slab.rs` tracks
   `nr_slabs`/`total_objects` actively via the ACTIVE
   `inc_slabs_node`/`dec_slabs_node` (slub.c:1711-1723 — now EXTRACTED,
   occurrence 0; the single-line-signature anchors match ONLY the
   active versions, not the multi-line #else stubs at 2068-2072), and
   `cache.rs` models `__slub_debug_enabled=false` (SLUB_DEBUG_ON
   unset). Verified the SLUB_DEBUG branches of the extracted fns are
   runtime-inert for the default caches: the `calculate_sizes` branches
   are gated by SLAB_POISON/RED_ZONE/STORE_USER (unset → geometry
   unchanged; only the `__OBJECT_POISON` clear runs), `bootstrap`
   iterates `n->full` (empty during init), `early_kmem_cache_node_
   alloc`'s `init_object` is a no-op (no RED_ZONE/POISON). Hence the
   counters are dump-eligible (the mirror tracks them; init is inc-
   only → no underflow). The harness (oracle_main.c) is the next
   dependency-ready task (d.1).

### 2026-12-18 — M-B.21d LANDED: xarray x.4 mutation + the xarray oracle differential

- Scope: the M-B.21d pair from the ledger — the x.4 mutation slice
  (implemented + host-battery-green in the prior session) and its C
  oracle (tools/oracle/xarray: generator + scenarios + harness +
  run.sh; Rust interpreter rust/xarray/tests/oracle_dump.rs).
- Determinism model unchanged from 21c: concrete corpus replay, byte-
  exact dumps, ×8 repeats per side. 41 frozen fragments (21c's 29-
  anchor RCU seam + rcu_seq_snap + the gfp enum/define blocks +
  xarray.h wholefile + xarray.c:33-961 + :1617-1746 +
  radix_tree_node_rcu_free + the radix alias); the gfp_bits span-cut
  #ifdef completed via a RECORDED synthetic pad (provenance.json
  `pad` field — frozen text untouched).
- Result: **DIFF-PASS 21135 lines, 0-line diff, ×8** both sides; C
  harness exit 0 (seam guards intact). Evidence docs/evidence/
  mb21d-xarray-oracle-20261218/.
- Corrections (all three oracle-first, then the mirror/tests updated):
  __GFP_BITS_SHIFT 27→24 (config-pinned enum count — the aggregate
  mark bit); per-config IS_ENABLED (kconfig.h config_enabled scheme;
  CONFIG_XARRAY_MULTI=1 live); entry-tokenized dump fields
  (ret/head/parent/slots — binary-relative pointers undiffable).
- Gates: cargo test -p xarray 37; workspace 459; clippy xarray
  --all-targets 0 + rcu 0; cargo check --target x86_64-unknown-none
  clean. Crate-only (xarray ∉ payload graph — no boot gate, per the
  rbtree/llist/rcu precedent).
- Debug method recorded: a one-line SHRINK fprintf in a /tmp copy of
  the generated fragment localized the aggregate-bit divergence in
  one run (frozen tree + out/ never edited).

### 2026-12-18 — M-B.22a + M-B.22b LANDED: the vmap_area-allocator design + the substrate/pool-family slice

- Scope: the design note (`docs/design/vmap-area-allocator.md`, the
  M-B.22 decomposition + pins + seams + oracle plan — the follow-up to
  the 21d NEXT: the vbq loop's vmap_area-allocator dependency) and
  22b: the `va_heap` substrate (the list.h ops, the `HeadTable`/
  `HeadSlot`/`VaHeads` head model, the `VaCache` + fail knob, the
  generic wrapper family), the `VmapAreaState` delegation refactor
  (oracle-gated: **670 lines byte-identical re-run**), the `VmapArea`
  field widening (flags/vm — the payload boot matrix ×8 covers it),
  and `VmapAlloc`'s vn_id codecs + node geometry + pool family +
  node_alloc.
- The key design call: the wrapper family lands ONCE (no duplication)
  parameterized by (tree, head); the oracle-proven class keeps its
  public API and delegates — the frozen oracle is the refactor's
  behavior gate (cheap, decisive).
- Borrow-architecture note: the `Heap` parts-bag pattern makes
  merge_or_add's cache-frees expressible without the
  disjointness-across-methods dance; the single no_std rewrite
  avoided a thread_local detour (caught in review, replaced before
  compile).
- Gates: cargo test -p vmalloc 37 (16 new); workspace 475; clippy
  --no-deps 0; no_std clean; boot matrix ×8 (the payload links the
  crate — the +96 B static absorbed into padding). Evidence docs/
  evidence/mb22b-va-allocator-substrate-20261218/.

### 2026-12-18 — M-B.22c LANDED: the vmap_area allocation path (the search + split + alloc + free)

- Scope: `find_vmap_lowest_match` (+ rollback), the fit/clip family,
  `__alloc_vmap_area` (+ the adjust-rule pin geometry),
  `alloc_vmap_area` (+ the 22c seams), `free_vmap_area`; the 17-test
  battery with the brute-force lowest-match cross-check fuzz.
- Process win: the FUZZ + invariant harness caught BOTH real
  model-bugs (the merge propagate restore; the field-store scalar
  mirror) — the design §7 "cross-check every state" guard paying for
  itself within its first run.
- Baseline-contract discoveries: the adjust rule is observable only
  through descent pruning; `node_alloc` returns the ENCODED vn_id even
  on a pool miss; the merge keeps the SIBLING object (C :1494-1499).

### 2026-12-18 — M-B.22d LANDED: the lazy/purge/decay choreography (+ 22c progress-log entry)

- Scope: the noflush-free → lazy → drain/purge → decay/pool-recycle
  → global-reclaim pipeline + the find cycles + the scripted
  workqueue seam; the 22c overflow seam upgraded to the REAL body.
- Process win #2: the fuzz invariant suite (the lazy_nr accounting
  bracket + membership uniqueness) plus the transient-head assertion
  led to a genuine BASELINE reading: C's `reclaim_list_global` splices
  entries out with `list_add` and leaves the source list head
  DANGLING (locals going out of scope) — the model mirrors it via
  entry re-INIT rather than pretending emptiness.
- Gate discipline: the "crate-only, no boot gate" claim was CHECKED
  (image hash comparison) — the rbtree `set_root`/`VaHeads` changes
  DID link into the payload (init_size 0xb60d→0xb60e), so the FULL
  ×8 matrix ran and passed. The comparison method (gzip-mtime noise)
  required decompressing/byte-reading the init_size field, not raw
  image hashes.

## Blockers / risks

- (none active yet)
- Recorded environment gaps: no `qemu-system-aarch64`, no `nasm` on host; cross-arch
  boot verification may need package installs or LLVM-based builds — to be resolved when
  the verification matrix requires them.

## Reference areas (outside this repo)

- `/home/jeremy/ferrinux-ref/linux` — immutable reference checkout (v7.3.9)
- `/home/jeremy/ferrinux-ref/linux-7.3.9.tar.xz` — official tarball
- `/home/jeremy/ferrinux-ref/sha256sums.asc` — kernel.org published checksums
### 2026-12-18 — M-B.22e LANDED: the va-alloc C-oracle differential (the full vmap_area slice, DIFF-PASS)

- Scope: the largest frozen-C oracle to date — 30 functions of
  vmalloc.c:947-2568 (the wrapper/augment family, the search/fit/clip/
  alloc/free path, the node/pool/preload layer, AND the 22d lazy/
  purge/decay choreography incl. the harness-COPY of
  `reclaim_and_purge_vmap_areas` with the excluded pcpu-blocks leg
  proven inert) vs the Rust `VmapAlloc` model over a shared
  3028-op corpus (11 hand scenarios + 60 seeds), 89,503 dump lines
  byte-identical, ×8 deterministic each side. The dump is the FULL
  observable state: the four tree classes (preorder, subtree scalars),
  five list classes + pool contents, per-object V lines (container +
  start/end/flags incl. STALE fields), the cache (stack + counters),
  the preload slots, the seven WARN slots, the seam/counter block,
  the per-node purged/skip flags.
- The lifecycle GUARD pattern (an op acts only on its precondition
  container; a mis-ordered op = two-sided `= skip`) kept the corpus
  inside faithful C without dropping any real code path — the
  guards themselves are differential-validated (247 skips).
- Findings fixed IN THE MODEL: (1) the alloc-path cache calls are
  NON-zeroing `kmem_cache_alloc[_node]` — the Rust model reset every
  alloc (invisible until stale-field V lines); now `Heap::alloc_raw`
  (raw) vs `alloc_va` (zalloc) with the three call sites switched —
  the 239 stale-field hunks went to zero in one step; (2) WARN_ONCE
  counters are keyed on first-fire-per-reset (dump-side latch);
  (3) the harness `cpu_online_mask` must be a POINTER (the C passes
  the kernel symbol by value as `const struct cpumask *`).
- Harness engineering worth reusing: `#line <start>` for per-fragment
  line-number fidelity (the WARN table keys = original lines, an
  unregistered site ABORTS); occurrence-selected anchors for the
  duplicate static/inline pairs (`rb_insert_augmented` #1 etc.);
  per-cpu vars as arrays indexed by the op-supplied
  `raw_smp_processor_id()`.
- Gates: vmalloc suite green (incl. the new `va_alloc_oracle` env-skip
  test), workspace green, clippy --no-deps 0, kernel-x86-64
  x86_64-unknown-none check clean. The model change is boot-relevant
  only in code size; no payload semantic shift (the alloc_raw/reset
  split mirrors the C exactly — no new statics).

### 2026-12-18 — SOURCE-TREE ALIGNMENT LANDED: upstream-mirrored hierarchy + workspace at repo root

- Mandatory architectural correction executed as a pure relocation:
  141+ renames (git history preserved; --follow works), 21 crates +
  setup block + build/dist artifacts moved into arch/x86/…, mm/,
  kernel/…, lib/, drivers/acpi/, tools/xtask; root Cargo.toml +
  Cargo.lock; rust/ reserved (README). No crate merged/split; no empty
  dirs; no placeholders.
- Mechanical fixes: 42 path deps recomputed (os.path.relpath),
  xtask Ctx/workspace_root 2-up resolution, fixture-constant
  re-depthing (acpi-parse/bootparam/e820/spinlock tests, eval38
  default), 14 oracle run.sh workspace refs, .gitignore pins,
  live-doc path rewrite; FROZEN history (docs/evidence/**, historical
  PROGRESS rows, publish-audit) intentionally untouched.
- Accident recovered transparently: kernel-x86-64/Cargo.toml truncated
  by the dep-rewrite script's aborted first pass → restored byte-
  identical from the staged git blob; see design note.
- Gates IDENTICAL pre/post: workspace 75 suites/548 pass/0 fail;
  clippy kernel 8, others 21; xtask build OK (header verify PASS);
  boot matrix 256/512/2048/4096 × reg/flag = 20/20; bootparam oracle
  DIFF-PASS re-run from new root. Evidence: docs/evidence/
  tree-alignment-20261218/. Mapping: maps/upstream-map.toml (+
  maps/README.md maintenance rules). AGENTS.md: permanent "Source
  architecture" section appended.
- Resumed the functional mission same-turn: M-B.42-F (PnP resource
  window) implementation is next against the new paths.

### 2026-12-19 — F.3a LANDED: the buddy OBJECT core (struct page / zones / free_area real objects)

- Layout oracle: the pinned defconfig lacks DEBUG_INFO, so a one-off
  reference build with the SAME .config + DEBUG_INFO_DWARF_TOOLCHAIN
  (no BTF: PAHOLE/BPF_SYSCALL dependency absent from the pinned
  config — deliberately NOT enabled, avoiding config drift) at
  /home/jeremy/ferrinux-ref/builds/btf-20261218T135138Z; gdb
  `ptype /o` pins: struct page = 64 (flags@0, buddy_list next/prev
  @8/16, mapping@24, index@32, private@40, page_type/_mapcount@48,
  _refcount@52, align 16 under HAVE_ALIGNED_STRUCT_PAGE); free_area
  72; struct zone full layout recorded. Flags encoding from
  bounds.h/.config: ZONES_PGSHIFT 56 (2 bits), NODES_PGSHIFT 58 (6
  bits), ZONEID (flags>>56)&0xff, PG_reserved bit 13,
  CHECK_AT_PREP = 22-bit mask, PGTY_buddy 0xf0<<24.
- New modules in the buddy crate (rust/mm/page_alloc/src/): `obj.rs`
  (PageObj 64B repr(C,align16) + links/zone_id/reserved/buddy-type/
  refcount/init_single_page/prep_free_flags — the VM_BUG colliders
  LIVE as ObjError); `store.rs` (PageArena — the SPARSEMEM_VMEMMAP
  flat pfn↔address translation incl. the list_key = &page->buddy_list
  field-address semantics); `objfree.rs` (ZoneObj/FreeArea 72B, the
  intrusive list.h primitives over slot keys, account_freepages
  (isolate/CMA dead legs, HIGHATOMIC=3 counter), __add/
  __del_page_from_free_list (bare — the merge loop does NOT
  re-account; the accounted variant is the rmqueue-leg entry), the
  FULL __free_one_page merge loop (page_is_buddy order/zone-id
  checks, pageblock merge guard, change_pageblock_range, the loop's
  buddy_pfn carrier, set_buddy_order, the FPI_TO_TAIL/
  buddy_merge_likely to_tail decision), free_one_page (llist drain
  LIVE-empty, FPI_NOLOCK/PREPARED fail-loud), split_large_buddy
  (pageblock cap), __free_pages_prepare (non-debug effect subset),
  __free_pages_core (MEMINIT_EARLY: ClearReserved + count-0 +
  managed +=), memmap_init (region×zone clamp walk + persistent
  hole_pfn + init_unavailable_range with the pfn_valid section
  model), memmap_init_reserved_pages, memblock_free_all (max_low
  clamp chunk decomposition, totalram fold); NR_FREE_PAGES /
  NR_FREE_PAGES_BLOCKS / nr_free_highatomic / managed / highest_
  memmap_pfn counters + the strict walk_free_list (LIST_POISON/
  corruption + cycle guards).
- VERIFICATION: the oracle runner gained the THIRD leg
  (tools/oracle/buddy-free/run.sh now diffs oracle-dump vs
  rust-dump vs rust-obj-dump; run: 558 lines, DIFF-PASS ×2 — the
  object core reproduces the FROZEN C byte-for-byte over the whole
  scenario corpus from real page state + intrusive lists, not from
  counts). New tests: tests/buddy_obj_tests.rs (9: layout pins;
  page-state semantics incl. SetBuddy/ClearBuddy collisions +
  init_single_page self-link; the 16 MiB pinned free case (list
  order, counters, head page states); the object-vs-COUNT-MODEL
  per-(zone,order,mt) list-ORDER + counter differential over 7
  geometries incl. cross-zone/hole/frag; hole+reserved page-state
  checks; BOTH buddy_merge_likely FPI_NONE legs with pinned block
  geometries (unhook via del_page_from_free_list_accounted — the
  rmqueue-leg); corrupt-list detection); tests/
  buddy_obj_oracle_dump.rs (the third-leg dump, same corpus
  grammar re-parsed independently).
- Debugging trail: two real bugs caught by tests — (1) link values
  must carry the &page->buddy_list FIELD address (page+8), not the
  page base (the C list_head semantics); (2) the merge loop must
  use the BARE __del_page_from_free_list (accounting happens ONCE
  per free at the loop top — NR_FREE_PAGES came out halved).
- Gates: buddy clippy 0; workspace 77 suites/570 tests 0 fail;
  payload clippy exactly the 8-baseline; NO payload code change —
  image 3df4faa0… boots matrix f3a-a 20/20 (boot path unchanged by
  design: the object core is dead code in the payload until F.3b).
- NEXT (F.3b, dependency-ready): the payload memmap backing —
  memblock-allocated arena at the mb9 site, the real init walk
  replacing the Mb9ZoneModel count-side memmap emulation, the
  PageReserved marking against live MB5C_RESERVED, then F.3d
  rewires nr_free_pages/totalram into the Memory: line + re-earns
  the mb12 gates from the object path.

### 2026-12-19 — F.3b LANDED: the payload memmap backing (real struct-page objects live in the boot)

- Boot-flow wiring (mb5c): (1) the hash-sizing pair (calc_nr_kernel_
  pages) RE-TIMED to the free_area_init TAIL (mm_init.c:1856 — the C
  order vs sparse_init; mb14_vfs_caches_early now takes the pair);
  (2) the FLAT VMEMMAP ARENA — one memblock_alloc at the sparse_init
  position (round_up(max_pfn,PAGES_PER_SECTION)×64B, PAGE_SIZE align,
  memset per memblock.c:1864) into the LIVE MB5C_RESERVED (the C
  memmap pages: never freed, PG_reserved at the free_all marking
  walk); (3) BuddyObjModel::init_in_place into the new never-dropped
  MB11_OBJ_MODEL static (no 7.6 KiB stack temp; buddy crate now
  deny(unsafe_code) + ONE reviewed allow — the AGENTS invariant
  documented on the fn); (4) memmap_init at mm_core_init_early:2635;
  (5) at the mb11 site: memmap_init_reserved_pages over the FINAL
  reserved list (the pinned C runs it inside memblock_free_all —
  free_low_memory_core_early, memblock.c:2454) + the STATE GATE +
  the object memblock_free_all + OBJECT-vs-COUNT gates + the
  post-free reserved-never-buddy scan.
- Gates caught two REAL bugs pre-green: (a) the reserved-membership
  predicate's tail-page bound (pfn_down vs C pfn_up — image_end is
  not page-aligned); (b) the marking-walk TIMING (an early probe at
  the sparse site failed on the per-cpu page — the pinned C marks
  reserved inside memblock_free_all). The FIRST smoke also FAULTED
  silently: the q35 m4096 top region ends at 6 GiB while the payload
  stub page tables map exactly 4 GiB → arena clamped to
  `min(0x1_0000_0000)` (the mb18f3_percpu precedent; deviation
  recorded: the C direct map covers all RAM).
- Observable delta ×4 geometries: ONLY the Memory: line (reserved +=
  exactly the arena 4/8/32/96 MiB — toward golden's memmap
  consumption; structural contract). All other windows byte-identical
  (hash sizes ×4, zones, zonelist, SLUB).
- Gates: workspace 570/0; buddy clippy 0; payload clippy 8-baseline;
  matrix f3b-a 20/20 on image 9e31b05ce8e1… Evidence
  docs/evidence/f3b-payload-memmap-20261219/. Inventories 07/08 +
  maps/upstream-map.toml updated.
- NEXT (F.3c, dependency-ready): the sparse mem_section/usemap
  structures + per-section memmap allocation (memory_present /
  sparse_init per-section memblock allocations vs the live reserved
  list), replacing the single flat arena allocation while keeping the
  flat pfn→address translation; then F.3d (the Memory: line + mb9/
  mb12 consumers re-earned from the object counters) and F.3e (count
  free-path retirement).

### 2026-12-19 — F.7b-live-2 LANDED: the REAL setup_IO_APIC irq_domain legs over the live IrqMatrix

- Era-2 ground truth (instrumented-reference FEXPR boot, docs/
  evidence/f7b-live2-era2-experiment-20261219/) DROVE the unit; three
  prior assumptions corrected in-record: FIFTEEN mp_INT entries (the
  era-2 README "SIXTEEN" prose typo carries a dated correction; raw
  prints max pin=15 idx=14), `sync_Arb_IDs` is DEAD on this family
  (golden LVR VER 0x14 AND AMD family 0xf ⇒ modern_apic TRUE both
  arms, zero ICR traffic — the crate still carries the complete
  dead-arm body incl. the verified 0x88500 ICR word), and
  `vector_assign_managed_shutdown` sets ONLY hw_irq_cfg (NO
  chip_data_update, NO 0xEF slot writes; the 14 VECTOR_SHUTDOWN slots
  come from the shutdown path, not trapfire writes).
- LIVE legs (state, gated at boot): full mp_irqs probe bookkeeping
  (isa_irq_to_gsi + 0→2 INVALIDATE + 10 identity appends + pin→entry
  bijection); `f7b_init_irq` (16-slot vector_irq prefill +
  init_ISA_irqs: XT-PIC chip + handle_level_irq bind over all 16
  descs, fresh desc DISABLED|MASKED, cascade arm gate-REFUSED);
  `setup_default_timer_irq` REAL PIC unmask (cached_irq_mask 0xfffe +
  master IMR 0xfe read-back, check_irq_resend -EINVAL leg);
  `f7b_setup_io_apic` complete (io_apic_irqs=~PIC_IRQS, dynirq_base
  24, setup_ioapic_ids + setup_ioapic_ids_from_mpc dead-gates, the
  24-pin setup_IO_APIC_irqs loop over the new apic::vector legs —
  per-pin pin_2_irq attrs/is_level, vector alloc fold deltas +
  {allocated=1,available=200,reserved=14} + AMAP bit-48, the
  mp_irqdomain_alloc bind chain, vector_irq end-state gates 0x30→
  desc0/0x32→desc2/14×VECTOR_SHUTDOWN, init_IO_APIC_traps proven a
  TRUE no-op); check_timer-post `x86_vector_activate_pinned` pair
  (empty-mask -EINVAL zero-change + assign_vector_locked early-return)
  replacing the F.7c slot-install model; ioapic_initialized after
  check_timer's out:.
- RETIREMENTS (no stand-ins survive): f7b_matrix_isa_reserves +
  f7c_bind_timer_chip deleted; F7C_TIMER_DESC → F7B_DESCS[16];
  isa_irq moved into MpChipData (the MP domain's chip_data).
  irq-core era-2 migration: IrqChip callbacks take the DESC;
  FlowOutOfModel::MaskAckCombined loud gate; handle_level_irq +
  handle_fasteoi_irq landed; i8259 unmask_irq live.
- Gates: host workspace 743/0 (727 + 10 apic f7b_live2_tests + 5
  irq-core flow_tests + 1 i8259 pic_tests — the era-2 cell replays
  the frozen oracle corpus through the REAL crate functions);
  touched-crate clippy 0 (cold cache); payload clippy EXACTLY the 8
  pre-existing sites; fmt-clean touched files. Image 6193d6dabb32c2
  a37cfa004254398afce9ec845ae4731bb11e914d5ad4b12249 (milestone
  f7b-live2). BOOT MATRIX 20/20 (docs/evidence/f7b-live2-20261219/
  matrix-f7b-live2/, attempts.txt pit-flake-only).
- NEXT (F.6c, dependency-ready, design note docs/design/
  f6c-timekeeping-tick-notes.md): the timekeeping core over the live
  tick stream — new crate under rust/kernel/time/, timekeeping_init +
  tk_setup_internals + __timekeeping_advance accumulation + NTP boot
  subset + RTC persistent read + the jiffies→tsc-early clock-swap leg
  at the done_booting select (timekeeping_notify/change_clocksource),
  tick_periodic's update_wall_time callback seam, then the matrix
  re-earn.

### 2026-12-19 — F.6c: timekeeping core + RTC persistent clock + tick seam — LANDED

- New crate rust/kernel/time/timekeeping (dep: clocksource;
  `src/lib.rs` + `src/ntp.rs`): the frozen kernel/time/
  timekeeping.c boot core — TkCore/TkFast/TkReadBase state models,
  tkd_basic_setup, tk_setup_internals (derivation + rebind shift
  conversion + cs_was_changed_seq), timekeeping_forward_now
  (max_cycles chunking), timekeeping_adjust + apply_adjustment
  (maxadj-warn/mult-overflow/nsec-underflow legs),
  logarithmic_accumulation + accumulate_nsecs_to_secs (+
  second_overflow hook), __timekeeping_advance (TK_ADV_TICK early
  return, ilog2/maxshift clamp), timekeeping_update_from_shadow
  (+ tk_fast latch publishes + clock_was_set_seq), timekeeping_init
  (InitReport validation arms), update_wall_time (AdvReport = the
  clock_was_set_delayed schedule_work ENQUEUED model),
  change_clocksource/timekeeping_notify, readers (ktime_get/
  with_offset/raw/coarse/boottime/real/getboottime64/
  valid_for_hres); ntp.rs = NtpData boot subset (ntp_init/
  ntp_clear/ntp_update_frequency boot tick_length,
  second_overflow full leap TIME_/STA_ machine + time_adjust
  drain trio + offset_chunk SHIFT_PLL; MAXPHASE/MAXFREQ/
  MAX_TICKADJ(_SCALED)/USER_TICK_USEC pinned from timex.h/ntp.c).
  16 host cells incl. the EXACT jiffies-clock tick sequence
  (1002-tick second roll), init clamp-polarity arms (wall < boot),
  the clock-swap forward/rebase cell, and the readers-consistency
  sweep — 16/16.
- x86-time `src/rtc.rs`: mach_get_cmos_time → mc146818_get_time →
  mc146818_avoid_UIP (RTC_SECONDS pre-UIP store + revalidate +
  post-callback UIP/seconds rechecks, UIP_RECHECK_DELAY 100 us,
  ms timeout, ≥100 ms slow-pr_warn report leg), RtcPio injected
  0x70/0x71 pair + udelay, RTC_ALWAYS_BCD-forced BCD decode,
  ACPI-century (address-parameterized CMOS read)/year≤69/mon--
  legs, bcd2bin, mktime64 (kernel/time/time.c:461 with the
  `mon -= 2; year -= 1` u32-wrap semantics), rtc_tm_to_time64
  (drivers/rtc/lib.c:180), mc146818_does_rtc_work; the FALSE
  pm_trace and read-failed legs live. 8 host cells (BCD constants,
  mktime64 known epochs + Jan/Feb/leap/2038/2106, happy decode
  with the 11-read port-traffic pin, UIP-retry + seconds-glitch
  legs, timeout -ETIMEDOUT, century fold, mach_get_cmos_time all
  arms) — 8/8. Set-direction (mach_set_cmos_time/mc146818_set_
  time/update_persistent_clock64) honestly ABSENT (sync_hw_clock
  GENERIC_CMOS_UPDATE work era — recorded).
- TICK SEAM: tick_periodic/tick_handle_periodic_core gained the
  `update_wall_time: &mut dyn FnMut()` parameter — the
  tick-common.c:99 leg is REAL now (RECORDED obligation retired
  in the crate docs + inventory-08 F.7c tracked-legs list);
  tick_setup_tests WALL_UPDATES once-per-tick assertion added.
- PAYLOAD: F6C_TK/F6C_NTP/F6C_CLOCK_WAS_SET_WORK/F6C_CS_SWITCHED/
  F6C_EXPECT_MULT statics + panic_model_timekeeping sentinel +
  F6cRtcPio (outb/inb_masked + PIT ch0 udelay — free-running at
  the era position); L115 window = REAL timekeeping_init: RTC
  wall (pm_trace=true, FADT-century=None golden pins), boot_offset
  = ns_to_timespec64(sched_clock_now()), clock = the REAL registry
  jiffies slot at the live counter read, C print-order preserved
  (warn legs before L115), live geometry gate re-earning the host
  pins (mult 256_000_000, shift 8, cycle_interval 1,
  xtime_interval 256_000_000, ntp_error 0, offs_real = -wtm,
  xtime_sec = wall); L258 window = framework done_booting switch
  + REAL change_clocksource (forward jiffies at live read,
  rebase onto slot_view(tsc-early) at live rdtsc, TK_UPDATE_ALL,
  IF-save/restore bracket = the C raw_spin_lock_irqsave,
  timekeeping_notify BEFORE the SwitchedTo print per
  clocksource.c:1156) with rebase geometry gates (both tkrs'
  cycle_last = new read, slot-derived cycle_interval/xtime_interval,
  ntp_error re-zeroed); f6c_ticker_read dispatch (jiffies pre /
  rdtsc post-switch — the recorded read-dispatch deviation);
  f6c_update_wall_time per-tick gate INSIDE the IRQ path:
  ntp_error EXACTLY 0 + multiplier == published slot (both boot
  clocks structurally exact), adjust warn/overflow/underflow legs
  = loud sentinels; clock_was_set_delayed → enqueued-bit state;
  f7c_ktime_get/f7c_valid_for_hres rewired from frozen-0/false
  placeholders to the live timekeeper (era consumers unchanged:
  PERIODIC-equality gate).
- Gates: host workspace **767/0** (743 + 16 timekeeping + 8 rtc);
  timekeeping/x86-time/tick clippy 0 all-targets (incl. the
  timekeeping crate getting #![no_std] for the payload target);
  payload clippy EXACTLY the 8 pre-existing sites; fmt-clean
  touched files. Image 0f33611d68a37d18cb39091b34bc515c80fd28e
  23a867594036afbed719cea55 (milestone f6c). BOOT MATRIX 20/20
  (docs/evidence/f6c-timekeeping-20261219/matrix-f6c-timekeeping/).
- NEXT: **F.5 — initcall engine + linker-section table**
  (rust/kernel/init): real do_initcalls() levels; the
  clocksource_done_booting fs_initcall (L258) is the natural first
  REAL registered initcall run through the table; announcement
  windows progressively replaced by real registered initcalls
  printing only after real success.

### 2026-12-19 — F.5: initcall engine + linker-section PREL32 table — LANDED

- New crate rust/kernel/init (`src/lib.rs`, no_std, no deps): the
  frozen init/main.c initcall subset — `initcall_from_entry` ==
  `offset_to_ptr` (compiler.h:261-264) with the SIGNED wrapping-add
  of the PREL32 cell (`typedef int initcall_entry_t`, x86-64
  CONFIG_HAVE_ARCH_PREL32_RELOCATIONS, init.h:113-117) + the
  `initcall_to_entry` (`.long fn - .`) encoder; `do_one_initcall`
  (:1365-1393) with the LIVE blacklist -EPERM leg (list_empty FAST
  PATH before any symbolization :1267-1268 + the strcmp membership
  loop :1279-1285), the preempt_count imbalance + `preempt_count_set`
  restore (:1378-1381), the `irqs_disabled()` -> `local_irq_enable()`
  leg (:1382-1385) and the `msgbuf[0]` WARN CONDITION as a report
  (the console render lives with the caller); `Blacklist` fixed-list
  substitute + `parse_blacklist_entries` reproducing the strsep loop
  semantics (empty tokens KEPT — `if (str_entry)` is a non-NULL
  test); `do_initcall_level` (parse_args hook BEFORE the walk per
  :1430-1438) + `do_initcalls` (levels pure..late, LEVEL_NAMES pin)
  + `do_pre_smp_initcalls` = the EARLY section (:1476-1483 — NOT
  level 0, the design-note correction). Recorded absent: tracepoints,
  add_latent_entropy, kallsyms symbolization (a payload name_of
  substitute covers exactly the registered fns), memblock blacklist
  storage, the C per-level cmdline kzalloc/strcpy scratch. 10 host
  cells (PREL32 round-trip incl. signed words + injectivity,
  level-order + names + parse-before-walk, early-only walk, -EPERM
  with callee-not-entered, fast-path zero-symbolization, IF-imbalance
  live restore, msgbuf byte order "preemption imbalance disabled
  interrupts ", silent nonzero ret, comma-split incl. empties +
  capacity count) — 10/10.
- link.ld: the `.initcall` output block — the full INIT_CALLS mirror
  (vmlinux.lds.h:945-963: __initcall_start + early, levels 0..5, the
  ROOTFS sub-level INSIDE the level-5 span, 6, 7, __initcall_end;
  all KEEP patterns; ALIGN(8)); dedicated block after .text (the
  payload has no .init segment — recorded layout deviation, cells
  r-x and read-only at runtime).
- PAYLOAD: clocksource_done_booting registered as the REAL fs_initcall
  — `#[no_mangle] f5_clocksource_done_booting` holds the ENTIRE L258
  window body (pre-gates, the F.6a done_booting/select, the F.6c
  change_clocksource IF bracket, the SwitchedTo render loop — the
  print now fires INSIDE the table walk after real success) + the
  `global_asm!` `.section ".initcall5.init"; .balign 4; .long fn - .`
  cell (gcc non-LTO form :255-261, stub==fn identity :246-248; fs ==
  LEVEL 5 per init.h:303 — the design note's initial `.initcall6.init`
  slip corrected against the reference vmlinux `...done_booting5`
  evidence); extern "C" table bounds + span slices; f5_run_initcalls
  runs do_pre_smp_initcalls then do_initcalls at the window position;
  the blacklist scans the saved cmdline (word boundary + engine comma
  split; fixed static list; bare-param/capacity = loud sentinels;
  timing deviation recorded); f5_render_warn = the :1386 WARN site;
  BOOT GATES: the emitted cell WORD re-derived via initcall_to_entry
  and compared BEFORE the call, table cell count == 1, early section
  empty, calls + blacklisted == 1, failed 0, no imbalance.
- Linked-table proof: nm __initcall_start == __initcall5_start ==
  0x1067e50, single cell, __initcall6_start == __initcall_end ==
  0x1067e54; the payload.bin word decodes onto
  f5_clocksource_done_booting (0x1049d40).
- Gates: host workspace **777/0** (767 + 10 init); init clippy 0
  (host --all-targets + as the payload dep); payload clippy EXACTLY
  the 8 pre-existing main.rs sites; fmt-clean touched files. Image
  cb0bff388c94a7c587e803c9e7040ae4e80a134875bd44cca7513cb537836a07
  (milestone f5). BOOT MATRIX 20/20
  (docs/evidence/f5-initcall-20261219/matrix-f5-initcall/; flag-256
  pit-flake 2 attempts).
- NEXT: **F.5b — migrate `hpet_late_init` into the table** (its
  fs-level cell precedes done_booting's in the reference build
  (hpet_late_init5 @ ffffffff837035a8 < ...done_booting5 @ ...35bc),
  so the L255-L257 lines move INTO the engine walk in stream order;
  the multi-cell fs span gets exercised end-to-end).

### 2026-12-19 — F.5b: hpet_late_init registered in the fs initcall table — LANDED

- The mb41f window's HPET body (ARAT sentinel, LIVE ACPI HPET table +
  GAS space_id/base bounds, general-cap comparators/period legs,
  per-channel FSB_CAP candidate legs, the L255-L257 renders, the
  HPET_CFG counter-reset/enable register leg) became the REAL
  `#[no_mangle] f5_hpet_late_init() -> i32` (arch/x86/kernel/hpet.c
  :1119-1156, fs_initcall :1156), registered by a SECOND
  `.initcall5.init` global_asm cell placed BEFORE the
  clocksource_done_booting cell — the reference table's order
  (hpet_late_init5 @ ffffffff837035a8 < done_booting5 @ ...35bc);
  the golden tail `if (!hpet_base.nr_clockevents) return 0` returns
  C's 0 (zero hpet clockevents on this family; cpuhp tail honestly
  unreached/out-of-model). The acpi_parse_hpet L66 replay now
  re-reads the same LIVE table.
- Gates: cells == 2, PER-CELL ordered decode (hpet cell word ->
  f5_hpet_late_init, second -> f5_clocksource_done_booting — the
  intra-level ORDER obligation graduated from recorded to LIVE),
  calls + blacklisted == 2, no imbalance/failed; name_of covers both
  fns (blacklist + WARN legs reach both names). Linked-table proof:
  0x1067f00 cells decode (nm + raw payload.bin bytes) onto
  0x1049660 / 0x1048a30 in reference order.
- Pinned-config detail CLOSED: CONFIG_KALLSYMS=y verified
  (defconfig-20261217T021654Z/.config:945) — the design note's
  outstanding flag; no golden cmdline carries initcall_blacklist=.
- Gates: workspace 777/0 (payload-only change); payload clippy
  EXACTLY the 8 pre-existing sites (line-identical); fmt-clean. Image
  61ab8e9741078b67a5d17442e73e36b96dbf26e4a181a1e5abc5451193dc21f3
  (milestone f5b). BOOT MATRIX 20/20
  (docs/evidence/f5b-hpet-20261219/matrix-f5b-hpet/; flag-4096
  pit-flake 2 attempts).
- NEXT: dependency-ready large tracks are the announcement-window
  prerequisites (F.8 device/driver core -> pnp windows; F.10 ACPI ->
  pnpacpi/acpi-scan windows; F.12 net core -> PF_INET/hash windows;
  F.11 tty -> serial pair). Sequencing decision: F.8 — the
  kobject/device core is the shallowest prerequisite that unlocks
  three window families; begin the F.8 design derivation from the
  pinned drivers/base/ source.

### 2026-12-19 — F.8a: kobject/kset core crate + ksysfs_init LIVE — LANDED

- New crate `rust/lib/kobject` (pkg kobject, #![no_std], no deps;
  upstream lib/kobject.c boundary): the FULL lifecycle state machine
  with the C function names — init/init_internal (:197-208, :333-358
  incl. the re-init pr_err event), set_name (:264-300 keep-name +
  '/'→'!' legs), add/add_varg/add_internal (:410-434, :360-372,
  :210-255: empty-name -EINVAL, parent kobject_get, kset fallback
  parent + join BEFORE create_dir, the -EEXIST error rollback,
  state_in_sysfs), get/get_unless_zero/put (:636-657, :730-740), the
  NON-DELAYED kobject_release (CONFIG_DEBUG_KOBJECT_RELEASE set-off:
  DEBUG_KOBJECT not set, defconfig :5326) + kobject_cleanup
  (:663-702 auto-__kobject_del ONLY when in_sysfs + parent-put skip +
  t->release + name free + put(parent)), del/__kobject_del
  (:585-641 auto-REMOVE leg), create/_create_and_add (:742-806), the
  kset family (:812-1025 incl. register's no-ktype + own-KOBJ_ADD
  legs, find_obj unless-zero, kset_release), kobject_get_path +
  path_length + fill (+retry, :107-172), and the kobject_uevent
  STATE subset (entry REMOVE flag :493-494, kset walk :500-502 + the
  REAL no-kset -EINVAL :504-510 — the kset's own registration uevent
  is that silent leg —, uevent_suppress :515-520, filter drop
  :522-529, ADD flag :594, __kobject_del auto-REMOVE :597-602).
  Misuse/error prints = sticky EV_* event bits (engine print model);
  slot-table/Kid representation + inline names + (parent,name)
  collision-as-sysfs-substitute + absent kernfs/netlink recorded in
  docs/design/f8-kobject-base-notes.md §4+§6.
- Payload: f8a_ksysfs_init (kernel/ksysfs.c:217-250) at the
  do_basic_setup stream position (init/main.c:1469, before
  driver_init :1470 and before do_initcalls :1473 == the f5 engine
  call): kernel_kobj = kobject_create_and_add("kernel", NULL) for
  REAL through the crate; F8A_KOBTAB/F8A_KERNEL_KOBJ statics are the
  load-bearing object state for F.8b/F.8c + the fs era; the C
  failure pr_err (:245) renders before the gate halts a diverged
  boot; endstate gate: name "kernel"/parent NIL/kref 1/initialized +
  in_sysfs/no uevent flags/no kset/events()==0.
- Gates: host kobject 17/17 (new); workspace 794/0; kobject clippy 0
  all targets; payload clippy EXACTLY the 8 pre-existing sites;
  fmt-clean. Image 48912ac376b4945333fea444ae14cc58cd8c81e2d6c49841f0e2a08e45416435
  (milestone f8a). BOOT MATRIX 20/20
  (docs/evidence/f8a-kobject-20261219/matrix-f8a-kobject/; flag-4096
  pit-flake 2 attempts). Stream 239 lines unchanged.
- NEXT: F.8b — the driver-model foundation crate rust/drivers/base:
  the driver_init sequence (drivers/base/init.c:22-46) with the
  PINNED 7.3.9 bodies — devices_init (core.c:4216-4243: devices_kset
  + dev/block/char kobjects + device_link_wq), buses_init
  (bus.c:1487-1502: bus_kset "bus" + system_kset "system" under
  devices_kset with the pr_err rollback), classes_init
  (class.c:648-654: class_kset "class"), firmware_init
  (firmware.c:20)/hypervisor_init (hypervisor.c:18), faux/of/
  swnode/auxiliary inits, platform_bus_init (platform.c:1613-1628:
  device_register(&platform_bus) + bus_register(&platform_bus_type))
  — the subsys_private + bus_register/class_register/driver_register
  + device_add match/probe machine. (Design note §3's older
  line-cites are superseded by these 7.3.9 positions.)

### 2026-12-19 — F.8b-i: driver-model registry (driver_init kobject-level members) LIVE — LANDED

- New crate `rust/drivers/base` (pkg drivers-base, dep kobject):
  BaseRegistry (drivers/base globals) + the six pinned kobject-level
  driver_init members with exact legs — devices_init (core.c:4216-
  4243, devices_kset + dev/block/char + the goto-rollback chain;
  device_link_wq recorded pending), buses_init (bus.c:1487-1502,
  bus_kset + system_kset-on-devices_kobj + the kset_unregister
  rollback + the pinned misnomer pr_err render text), classes_init
  (class.c:648-654), firmware_init (firmware.c:20-27 — firmware_kobj
  NULL-parented, the 7.3.9 shape), hypervisor_init (hypervisor.c:
  18-24), software_node_init (swnode.c:1218-1223, swnode_kset on
  kernel_kobj, the void-fn pr_err-continue leg).
- Payload f8b_driver_init at the EXACT sequence position (ksysfs
  :1469 -> driver_init :1470 -> do_initcalls :1473 == f8a/f8b/f5
  order); pending members keep their sequence slots (bdi, devtmpfs
  [golden L153 stays with its window until the fs era], faux
  faux.c:236, platform platform.c:1613, auxiliary, memory/node/cpu/
  container -> F.8b-ii/iii + F.8c); of_core_init COMPILED OUT
  (CONFIG_OF unset, defconfig :1682) — honest absence. Gate: the
  11-object/5-kset registry endstate (names/parents/refcounts —
  dev=3 parent transfers, devices_kobj=2, kernel_kobj=2 via
  swnode), in_sysfs, zero uevent flags (all registration uevents
  take the real no-kset -EINVAL leg, kobject_uevent.c:504-510),
  events()==0; C failure prints render before a gate halt.
- Gates: host drivers-base 6/6; workspace 800/0; kobject+
  drivers-base clippy 0; payload clippy EXACTLY the 8 pre-existing
  sites; fmt-clean. Image d67a8d5232db8700b190572dc1f8ec6eaafb03485f4142a154d059a0531ef38d
  (milestone f8b). BOOT MATRIX 20/20
  (docs/evidence/f8b-driver-init-20261219/matrix-f8b-base/; reg-256
  pit-flake 2 attempts). 239-line stream unchanged.
- NEXT: F.8b-ii — the device/driver core in rust/drivers/base:
  subsys_private, bus_register (bus.c:497+ — verify pinned lines),
  class_register, driver_register/bus_add_driver, device_initialize/
  device_add/device_register/put_device, the driver_match_device +
  probe machine, DEVICE_KTYPE/device_uevent_filter + bus_ktype/
  bus_uevent_filter wiring, root_device_register.

### 2026-12-19 — F.8b-ii/iii: device/driver core + platform/faux/auxiliary buses LIVE — LANDED (matrix f8b-stack 20/20)

- Scope: the device-core members of driver_init at their exact
  init.c:35-38 slots on the LIVE boot state — bus_register/
  class_register/driver_register + subsys_private +
  device_initialize/device_add/device_register/put_device + the
  full match/probe/bind machine + device/bus uevent filters +
  platform_bus device + platform_bus_type + faux_bus_init (root
  device + bus + faux_driver) + auxiliary_bus_init, in
  rust/drivers/base {model,devcore,bus,class,drv,dd,platform,faux,
  auxiliary}.rs with rust/lib/kobject extensions (owner release ctx,
  alloc_kobject, kset_create_with, kset_alloc_bare, free_kset_rec).
  14 new devcore host cells (30 total drivers-base).
- Payload f8b_driver_init: registry gate 23 objs/14 ksets +
  device-core endstate gates (bus_kset trio shapes + ADD-live,
  per-bus devices/drivers ksets ADD-dropped, devices_kset plain
  pair + flags, faux drivers-kset membership, model shape 2/3/0/1)
  + print-ring gate; divergence HALTS.
- REGRESSION + FIX (first live execution of the gates): matrix
  f8b-probe (image 3c32ed62) 16/20 — the 4 failing legs were the
  per-geometry check_rcu_window checks (4 flag boots HUNG at the
  tick chain: gdb watermark peak 12304 B of the 16 KiB boot_stack
  at the FIRST tick (75%), stack under-ran its floor into
  GLOBAL_CLOCK_EVENT -> #GP storm). Fix: #[inline(never)] on
  f8b_driver_init/f8a_ksysfs_init/f5_run_initcalls + boot_stack
  0x4000->0x8000 RECORDED DEVIATION (unified payload stack vs the
  baseline boot_stack+init_stack sequence; post-fix watermark
  12176/32768 = 37% at first tick). Full record
  docs/evidence/f8b-probe-20261219/README.md (raw artifacts of
  BOTH matrix runs preserved in that directory).
- LIVE-EVIDENCE GATE FIX: the child-kset gate expected refcount 1
  for every bus's drivers kset; the FAUX kset is 3 upstream —
  driver_register(&faux_driver) (faux.c:247) -> bus_add_driver
  sets priv->kobj.kset = drivers_kset with parent NULL
  (bus.c:776-779) -> kobject_add_internal takes BOTH the
  kset-as-parent reference and the kobj_kset_join/kset_get
  reference (kobject.c:227-233). Live was right; gate corrected to
  per-bus refs [faux 3, platform 1, auxiliary 1]. Cross-checks:
  devices_kset want 6 (+2-pair x2) and faux subsys 4 (incl. the
  bus_add_driver persistent bus ref) live-PASS as derived.
- Verification: matrix f8b-stack on image
  93e59033a18b9024bf837d633dc5190336414411a6fda2a8cf04abcdca92a58a
  (milestone f8b4) = 20/20 DIFF-PASS, all 8 boots first-attempt;
  workspace 824/0; drivers-base clippy 0; payload clippy EXACTLY
  the 8 baseline sites; fmt-clean.
- HARNESS NOTE (tracked): run_matrix.sh boot_model treats
  "not pit-fail" as reached-model, so HUNG boots mis-label as
  reached-model in attempts.txt — the cmp VERDICT lines remain the
  binding checks; strengthen boot_model (MB5A sentinel) BEFORE the
  f8c matrix (strengthening only; never weaken).
- NEXT: F.8c (see execution pointer): restore
  /tmp/opencode/main-f8c-worktree.rs over main.rs, re-apply the 3
  stack/gate fixes it predates, build f8c1, matrix f8c, commit.

### 2026-12-19 — F.8c: /sys/devices/system subsystems (memory/node/cpu/container) LIVE — LANDED (matrix f8c2 20/20)

- Scope: the four remaining functional driver_init members
  (init.c:39-42) LIVE at the do_basic_setup position over boot
  state: subsys_system_register (PRE-SET kobj.parent,
  system_root_device_release, dev_root, rollback), memory_dev_init
  over the LIVE sparse present-section walk (PHYSICAL block ids,
  early_node_zone_for_memory_block over PopulatedZone, add_nid),
  node_dev_init + register_node + register_memory_blocks_under_
  nodes over LIVE memblock regions, cpu_dev_init + register_cpu
  (offline_disabled = !arch_cpu_is_hotpluggable) + vulnerability
  get/put churn, container_dev_init ignored-return pr_err leg.
  Payload gate set: 7-bus want table + klist walks, FULL
  devices_kset membership plan vs INDEPENDENT sparse/ACPI/SRAT
  derivations, subsystem table counts, dev_root cross-checks.
- 10 system_tests cells (drivers-base 30/30); workspace 824/0;
  base clippy 0; payload clippy EXACTLY 8 baseline sites; fmt.
- Boot verification corrected THREE gate expectations (the base
  crate was correct in all three; the gates were derived from
  reading, not yet live-executed):
  1. per-bus drivers_kset refcount (faux 3 — the F.8b fix, which
     the F.8c gate copy had not inherited): f8c1 halted.
  2. system root-device refcount = 1 + members (kobject_add_
     internal parent-get; host :166/:268/:360 corroborated):
     f8c2 smoke halted at `system root device shape`.
  3. memory devices are named by PHYSICAL block id
     (memory.c:172/:806): at -m 4096 the 3-4 GiB hole splits the
     set into memory0..23 + memory32..39; matrix f8c = 19/20
     (flag4096 `member name` halt, while flag-256/512/2048 and
     ALL protocol-only reg boots passed — geometry matrix must be
     read per-leg); gate now collects want_mem_ids from the same
     sparse walk. Re-earned 20/20 on matrix f8c2 (image
     22e7479d3fcc481994c16db95a56bb1378e444eee5e6ab70fbc80ac54d1cf42e,
     milestone f8c3, all 8 boots FIRST attempts).
- Evidence docs/evidence/f8c-system-20261219/ (both matrix runs
  + smoke log + gate-fix derivations). maps/upstream-map.toml
  F.8c status -> LIVE. 08 F.8c entry -> LANDED.
- NEXT: F.9 design notes (docs/design/f9-pci-notes.md) from the
  pinned call graph (legacy.c pci_subsys_init / init.c
  pci_arch_init / direct.c conf1 / mmconfig-shared / acpi.c host
  bridge / probe.c root-bus+scan+BAR), then the PCI object
  implementation replacing the mb37f/mb40f/mb44f announcement
  models; pre-F.9 harness task: boot_model MB5A-sentinel
  strengthening (never weaken).

### 2026-12-19 — F.9a: resource core (rust/kernel/resource) LANDED (host-verified, no boot surface)

- Scope: the kernel/resource.c tree core + ioport.h representation
  as a ResourceTree slot table: __request_resource (three
  out-of-root guards, sorted insert, conflict), __release_resource
  (release_child=true plain-unlink vs false child re-home splice),
  __release_child_resources (recursive unlink + [0,size-1] reset
  keeping flags), __insert_resource (containment descent
  `for(;; parent = first)`, exact-match break, first==parent
  conflict, first==new WARN event, "Partial overlap? Bad" scan,
  child re-home), __request_region_locked (BUSY|type|ext derived
  from parent, desc inheritance, descend-past-non-busy, iomem
  device-private event, muxed CONDITION detection + honest -EBUSY),
  __request_region/__release_region (alloc/free, (holder,
  is_child) **p link model, descend-past-container, exact-busy
  match, nonexistent-resource event). Constants pinned
  ioport.h:37-75 + desc enum :136-147.
- Two first-live-execution fixes (same lesson class as F.8c gate
  fixes): (1) errno constants were defined NEGATIVE while the code
  negates at call sites -> +EBUSY/+EINVAL double-negation;
  (2) __release_region's **p needs the child-link flag (a
  sibling-only holder model mis-splices the :1438 descent).
  Tests caught both; final expectation adjustments were the
  freed-slot read (slot() -> None) and bool-assert clippy hygiene.
- Verification: 17/17 cells, crate clippy 0 all-targets, fmt 0,
  workspace 841/0 (824 + 17). dist/ untouched (no payload change);
  f8c2 22e7479d remains the boot regression state. maps
  crate-kernel-resource unit entry, 08 F.9a LANDED row, evidence
  docs/evidence/f9a-resource-20261219/.
- NEXT: F.9b per f9-pci-notes.md §4 (resolve §5 open questions
  from pinned source first), then F.9c.

### 2026-12-19 — F.9b-1: PCI access layer (rust/drivers/pci) LANDED (matrix f9b1 20/20)

- Crate half `9a5dc2d` + payload wiring (part 2/2): conf1/conf2
  raw ops + guards + sanity/type1/type2, direct_probe with the
  REAL request_region on the LIVE ioport_resource, ECAM
  sorted-table/parse/reserved-shrink/reject/arch-init chain,
  pci_arch_init + pcbios $PCI-scan leg; golden #1-#3 rendered
  from the crate print ring; end-state gates over live table/tree
  (ops selectors, port_cf9_safe, pcibios_last_bus, region-vs-live
  -MCFG, conf1 ioport child, event bits zero). Matrix **f9b1
  20/20** on image 54b866cc…; 14 differential cells; §5 open
  questions Q2/Q3/Q5/Q6 resolved (notes §7). Evidence
  docs/evidence/f9b1-access-20261219/.

### 2026-12-19 — F.9b-2: PCI objects + scan LANDED (matrix f9b2b 20/20)

- Crate half `8255ce1` (8 cells at the time) + payload wiring
  this unit. mb36f feeds the REAL pci_create_root_bus from the
  LIVE `_CRS` walk; mb37f runs the REAL
  pci_scan_child_bus_extend + pcibios_resource_survey +
  pcibios_allocate_rom_resources (415 lines of ad-hoc scan
  deleted); #8/#9 + the 20 scan lines render byte-exactly from
  the crate print ring. pcibus_class_init/pci_driver_init are
  REAL `.initcall2.init` cells (System-map order …334c<…3350);
  the engine walk split f5_run_postcore_initcalls (levels 0..=3)
  / f5_run_initcalls (4..=7) with LIVE bus_is_registered +
  class_to_subsys gates; f8a_ksysfs_init + f8b_driver_init moved
  to the do_basic_setup position (init/main.c:1466-1475, silent
  at both positions).
- THE PER-SIZE _CRS CONTRACT (found BY the first f9b2 matrix,
  17/20: flag-256/512/4096 panicked the pinned-geometry gate):
  the q35 windows are memory-size dependent (32-bit hole start =
  VM RAM top, end fixed 0xafff_ffff; 64-bit hole a fixed-32GiB
  window sliding above RAM; the other FOUR windows firmware
  constants) — the announcement model had printed the 2048
  geometry at EVERY size, a deviation no era checker compared.
  Gates now pin the four constants + derive the two RAM-top
  windows from invariants (END/alignment/envelope/live-kernel-
  e820 RAM non-overlap); the bogus "validate against
  iomem_resource.end" panic REMOVED (no such upstream leg —
  arch/x86/pci/acpi.c:500-522 filters only BUS + pcicfg); the
  32GiB constant fixed to 0x0008_0000_0000. RESULT: all four -m
  sizes render their OWN golden's 31-line PCI region
  byte-exactly (persize-window-scan-comparison.txt) — strictly
  stronger than the announcement model ever was.
- Live fact: QEMU e1000 MASKS the DEVCTL EXT_TAG write (read-back
  0x0000; same-leg FLAGS/DEVCAP 0x0091/0x00008020) — the gate
  pins the access + the ext_tag_set belief bit; the crate
  emulator models the masking (wmask 0). Notes §8/§10.
- Verification: matrix **f9b2b 20/20** (image 38569bae…, one
  pit-flake retry at flag-256), 9 crate cells (per-size geometry
  contract added), workspace 864/0, pci clippy 0 both targets,
  payload clippy EXACTLY the 8 baseline sites, fmt clean.
  Evidence docs/evidence/f9b2-scan-20261219/.
- NEXT: F.9c-1 (ACPI root-bridge leg: pci_acpi_crs_quirks #4/#5 +
  acpi_pci_root_add #6 + _OSC trio #7 + #10 feeding the LANDED
  create_root_bus/scan) per f9-pci-notes §9; the mb34/36f literal
  windows retire then. _OSC design decision pending (AML
  interpreter era vs explicit model — decide from pinned
  negotiate_os_control before implementing).

### 2026-12-19 — F.9c-1: ACPI `_OSC` negotiation + host-bridge legs LANDED (matrix f9c1b 20/20)

- Scope (functional-first, f9-pci-notes §9): golden L177 platform
  `_OSC` support-mask, L185-L187 `acpi PNP0A08:00: _OSC:`
  support/missing/granted trio, L196 `OS native features` —
  produced by EXECUTING the LIVE firmware AML, replacing the
  B-36-2 deferrals (which the windows anchored AROUND, never
  faked).
- Crate half (`7945c2a`): acpi-parse `exec.rs` scoped AML
  interpreter (CreateDWordField/If/Else/Store/And/Or/LEqual/LNot/
  Return/LocalN/ArgN/inline Buffer over the LIVE parsed namespace,
  ACPICA field-copy-in; every other opcode an explicit
  AmlBadOpcode/AmlOperandType/AmlNotInit/AmlNoReturnValue) +
  `osc.rs` bus.c/pci_root.c negotiation legs + decode tables +
  mixed-endian guid_parse; 10 host cells anchored on the LIVE
  DSDT fixtures executing the actual 117-byte `_SB_.PCI0._OSC`.
- Payload half (this commit): mb36f platform leg (config-derived
  0x2a7eee mask gate, LIVE `\_SB_` probe — no `\_SB_._OSC` on q35
  → the silent-Err return arms per bus.c, an Ok would be out of
  the byte-exact contract → explicit detection);
  negotiate_os_control (LIVE ext-cfg support bit via
  raw_pci_ext_ops, REQ gate, event-rendered trio, granted==0x14 +
  support_set read-back gates, FADT NO_ASPM drift check); #10
  render from the OSC_OWNER clear-only decode (pci_root.c:996-
  1000) into the real pci_host_bridge native_* fields (all-native
  probe.c:672-677 defaults set inside pci_create_root_bus) + the
  native-BITS state gate (only PME set); L181/L182 now RENDER from
  MB36F_USE_CRS/MB36F_USE_E820 mirrors and the pcicfg-drop leg
  consumes the CRS static; GATE_TOKENS += pcie_ports/pcie_aspm;
  `host_bridge_osc_owner` + f9c1 cell in the pci crate; `uid2`
  render helper.
- HARNESS CONTRACT MIGRATION: check_rcu_window.py [5] modeled the
  pre-F.9c-1 deferred era (16 anchored lines, golden cut at the
  last root-bus-resource line). Matrix f9c1 = 16/20 with EXACTLY
  the four `FLAG <size> check_rcu_window` failures being that
  model shift (all 16 REG-CMP + other flag checks green; the
  boots themselves byte-matched the goldens). [5] migrated:
  golden window cut moved to the FIRST device line, five new
  anchors (platform mask, trio, OS-native) → 21-line anchored
  byte-exact comparison at all four sizes (strictly stronger);
  matrix **f9c1b 20/20** on image e2ad1929….
- Verification: per-size boots L176-L198 BYTE-EXACT vs all four
  reference goldens (incl. the five new lines); workspace 875/0;
  payload clippy EXACTLY the 8 baseline sites (+8 line shift from
  uid2); fmt clean per crate; evidence
  docs/evidence/f9c1-osc-20261219/ (matrix.out + matrix/ + logs +
  build-record).
- NEXT: F.9c-2 pci_link objects (#17) per f9-pci-notes §11
  (implementation map + live firmware facts line-verified
  2026-12-19); then F.9c-3 vgaarb (#18).
