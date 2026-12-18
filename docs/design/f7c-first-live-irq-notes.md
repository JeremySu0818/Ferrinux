# F.7c — the first live interrupts (check_timer completion + timer_irq_works)

Status: **IN PROGRESS** (started 2026-12-19 on top of F.7b-LIVE `8b4356f`).
Track: docs/inventory/08 F.7 bullet. Predecessors F.7a `fa57ae2`,
F.7b-PARTIAL `0826906`, F.7b-LIVE `8b4356f`.

## Goal (call-graph-derived, not log-derived)

Complete `x86_late_time_init` (kernel/init/main.c `rest_init` era —
`late_time_init`, x86_init.c:103 arms `hpet_time_init`) through
`check_timer()`'s POST-print legs, then take the boot slice's FIRST
`sti` inside `timer_irq_works()` and prove the interrupt pipeline with
the `time_after(jiffies, t1 + 4)` receipt. `out: local_irq_enable()`
leaves interrupts live for the remainder of the boot slice
(upstream's own state — every golden line after L121 boots with ticks
running).

Upstream leg order (all inside the payload's mb29 window, which is
already byte-order-correct):

1. `hpet_time_init` (time.c:57) → `hpet_enable()` (hpet.c:991): the
   REAL MMIO init over the ACPI HPET table + 0xFED00000 window —
   `is_hpet_capable`, `hpet_set_mapping`, `hpet_cfg_working`,
   `HPET_PERIOD` sanity + `hpet_freq = FSEC_PER_SEC / period`,
   `HPET_ID` channels + `HPET_ID_LEGSUP`, per-channel `Tn_CFG`
   sanitize WRITES, `hpet_counting` (counter monotonic over
   `udelay(1)`), `clocksource_register_hz(&clocksource_hpet, freq)`
   (L119 re-earned from the LIVE period — the pinned 10 ns capability
   constant is retired), `hpet_legacy_clockevent_register(ch0)`
   (hpet.c:419): `hpet_init_clockevent(rating 50)`, the QEMU
   "assume periodic works" FORCE leg (`features |= FEAT_PERIODIC`,
   `set_state_periodic`), `hpet_enable_legacy_int()` (real
   `HPET_CFG |= HPET_CFG_LEGACY` write),
   `clockevents_config_and_register(&hc->evt, hpet_freq,
   HPET_MIN_PROG_DELTA, 0x7FFFFFFF)`, `global_clock_event = &hc->evt`.
2. `clockevents_config_and_register` (clockevents.c:562): min/max
   ticks, `clockevents_config` (sec = max_delta/freq = 21,
   `clockevents_calc_mult_shift` — INVERTED from the clocksource
   direction: from=NSEC_PER_SEC to=freq), `cev_delta2ns` min/max;
   `clockevents_register_device` → state DETACHED → cpumask boot-CPU
   → `tick_check_new_device` (tick-common.c:326): no curdev →
   `tick_setup_device`: `tick_do_timer_cpu = 0`,
   `tick_next_period = ktime_get()`, `td->mode = PERIODIC` →
   `tick_setup_periodic`: `tick_set_periodic_handler`
   (`event_handler = tick_handle_periodic` — the REAL binding,
   tick-internal.h:95), functional device,
   FEAT_PERIODIC && !broadcast → `clockevents_switch_state(PERIODIC)`
   → `__clockevents_switch_state` → `hpet_clkevt_set_state_periodic`
   (hpet.c:299-330 FULL body: stop counter, `delta = (NSEC_PER_SEC/HZ
   * mult) >> shift` = 100000 cycles at the 100 MHz QEMU counter
   (1 ms),
   `cmp = now + delta`, cfg |= ENABLE|PERIODIC|SETVAL|32BIT, FIRST
   CMP write = cmp, `udelay(1)`, SECOND CMP write = delta (AMD 81xx
   period leg), start counter).
3. `setup_default_timer_irq` (time.c:44): `request_irq(0,
   timer_interrupt, IRQF_NOBALANCING|IRQF_IRQPOLL|IRQF_TIMER,
   "timer")` — the action-chain leg: irqaction linked onto desc 0;
   `irq_activate` → `irq_domain_activate_irq` with the legacy
   PRE-MAP state (`irqd->domain == NULL`) — `__irq_domain_activate_irq`
   skips both domain ops and just sets `IRQD_ACTIVATED`
   (irqdomain.c:1978-2015); then `irq_startup(IRQ_RESEND,
   IRQ_START_COND)` runs IMMEDIATELY (7.3.9 has no NEEDS_STARTUP
   deferral): depth=0, chip still `no_irq_chip`
   (`.irq_startup = noop_ret` → 0, dummychip.c:39-46; no
   mask/unmask/`irq_set_affinity` slots) →
   `__irq_startup` → `irq_enable` (fresh state is `depth=1` +
   `IRQD_IRQ_DISABLED` per irqdesc.c:131 — DISABLED cleared,
   `unmask_irq` early-returns NOT-masked) → `IRQS_STARTED`.
   CORRECTED leg (supersedes the first draft of this note):
   `startup_ioapic_irq` NEVER RUNS for IRQ0 in this golden family —
   it is `ioapic_chip.irq_startup` (io_apic.c:1854, body :1564-1577)
   and `irq_startup` has no call site after the install era (mb29
   `mp_irqdomain_alloc` installs chip/handler/chip_data without
   startup; check_timer only de/activates). The `legacy_pic->
   irq_pending` IRR-poll leg lives only inside `startup_ioapic_irq`
   and is thus NOT part of this boot slice (i8259 `irq_pending` is
   still ported + host-tested for the later enable paths).
4. `intr_mode_init` → the existing APIC-switch/`f7a_setup_local_apic`
   /`f7b_enable_io_apic`/`end_local_APIC_setup`/`f7b_matrix_isa_reserves`
   legs (unchanged) + the NEW chip-data leg: the `mp_chip_data`
   object for virq0/pin2 (the `ioapic_setup_irq_data` + entry +
   irq_2_pin + attr half of `mp_irqdomain_alloc`, io_apic.c:858-859
   binding `handle_edge_irq` because `!is_level`) — the minimal slice
   the check_timer legs consume; the REST of the domain machinery
   stays the recorded F.7b-live-2 leg.
5. `check_timer` prologue + `..TIMER` line (LANDGED F.7b-LIVE,
   unchanged) then the POST-print legs (io_apic.c:2097-2125):
   `pin1 != -1`, `no_pin1 = 0` → `find_irq_entry(0, 2, mp_INT)` →
   `irq_is_level(idx)`: override 0→2 flags 0x0000 = `conforms to
   bus spec`, bus ISA (mp_bus_not_pci bit 0 CLEAR) → EDGE,
   active-high (io_apic.c:664-757) → NO `unmask_ioapic_irq` leg.
    `irq_domain_deactivate_irq` → `mp_irqdomain_deactivate` →
    `ioapic_mask_entry(0, 2)` (io_apic.c:327: masked-only entry both
    words, LOW word first) + read-back gate.
    `irq_domain_activate_irq(irq_data, false)` → hierarchy: the
    vector-domain leg installs the `vector_irq[0x30] = desc0` entry
    (upstream `assign_vector_locked`, vector.c:191 — the legacy
    assignment was already taken by the F.7b boot replay, this
    installs the dispatch side; the legacy vector-domain activate
    itself is the state-checked no-op, vector.c:381-389/:461) →
    `mp_irqdomain_activate` (io_apic.c:2933) →
    `ioapic_configure_entry` (`ioapic_setup_msg_from_msi` takes
    {vector, delivery_mode, dest_mode, ir bits} from the parent
    vector domain, then `__ioapic_write_entry` per `irq_2_pin` entry,
    HIGH word first) → `__ioapic_write_entry(0, 2, entry)` — the
    chip-data entry {vector 0x30, delivery Fixed, dest phys, dest 0,
    edge, active-high, UNMASKED} (`mp_preconfigure_entry`
    io_apic.c:2843-2856 sets `entry.masked = is_level` — pin2 is
    EDGE, so the RTE is written UNMASKED at activate) + read-back
    gate. NO `startup_ioapic_irq` leg runs here (see the step-3
    correction — the `legacy_pic->irq_pending` IRR poll is confined
    to that never-taken `ioapic_chip.irq_startup`).
6. `timer_irq_works()` (io_apic.c:1519): `t1 = jiffies`;
   `local_irq_enable()` — THE FIRST `sti` OF THE PAYLOAD;
   `delay_with_tsc()` (io_apic.c:1475): rdtsc-start, spin
   `pause`-ing while `(now-start) < 40_000_000_000/HZ &&
   time_before_eq(jiffies, t1+4)` (HZ=1000 → a 40M-TSC-cycle cap ≈
   10.8 ms at the golden 3.686 GHz, the jiffies exit at ≥5 ticks);
   `local_irq_disable()`; `return time_after(jiffies, t1 + 4)`.
   On the golden VM the receipt consumes: HPET ch0 periodic 1 kHz
   legacy-routed edges + residual PIT pin2 edges → vector 0x30 →
   `handle_edge_irq` → EOI via the ack chain → `timer_interrupt` →
   `global_clock_event->event_handler` = `tick_handle_periodic` →
   `tick_periodic(0)` → `do_timer(1)` → `jiffies_64 += 1`.
   On success: `disable_timer_pin_1` = 0 → no `clear_IO_APIC_pin`;
   `out: local_irq_enable()` — interrupts stay LIVE for tsc_init and
   every later window (the golden boots exactly like this; the PIT
   is NOT stopped in this era, and its residual pin2 edges are part
   of the same upstream environment).
7. The `!global_clock_event` early-return gate at check_timer top is
   now a REAL state check (step 1 installs it). `no_timer_check`
   (the documented cmdline escape: `timer_irq_works` returns 1
   WITHOUT ticks) is scanned from the live cmdline like the other
   window options; it is never set on the golden family.

## The interrupt pipeline (new crates)

`rust/kernel/irq/core` (`irq-core`): `irq_desc` (istate flags, depth,
kstat per-cpu counts, action chain, chip ops, generic chip-data `D`),
`handle_edge_irq` (chip.c:605-646 semantics: can-handle→mask_ack,
kstat_incr, `chip->irq_ack`, action loop, IRQS_PENDING unmask re-leg),
`handle_irq_event`, `irq_startup`/`__irq_startup` (7.3.9: NO
NEEDS_STARTUP deferral — startup runs at `request_irq` against the
then-current `no_irq_chip`; see the step-3 correction above), `common_interrupt` dispatch
(`vector_irq[]` lookup, set_irq_regs state, `irq_enter/exit`
hardirq-depth + softirq-pending check — an invoke with pending != 0 is
an explicit out-of-model panic since `__do_softirq` belongs to a later
era), and the honest spurious leg: an unclaimed device vector takes
upstream's `pr_emerg_ratelimited("No irq handler for %d.%u\n")`
byte-exact + `apic_eoi()` (loud by construction — the line cannot
appear in a passing boot diff).

`rust/kernel/time/timer`: `jiffies_64` (INITIAL_JIFFIES
`(-300*HZ) as u32`, `do_timer(ticks)` = `jiffies_64 += ticks` +
the recorded `calc_global_load` obligation), `time_after`/
`time_before_eq` (jiffies.h signed-difference wrap semantics).
`F6D_JIFFIES_64` in the payload migrates here; timestamps are
UNAFFECTED because the sched-clock TSC key is on since F.6b (the
jiffies fallback leg is pre-TSC only).

`rust/kernel/time/clockevents`: the `ClockEventDevice` object, the
state machine subset (`SHUTDOWN/PERIODIC/…` +
`__clockevents_switch_state`), `clockevents_config_and_register`,
`clockevents_calc_mult_shift` + `cev_delta2ns` (reusing the verified
`clocksource::clocks_calc_mult_shift` — the same linkage as upstream's
`EXPORT_SYMBOL`), `clockevents_register_device` +
`clockevents_program_event` (`delta <= 0 && !force → -ETIME` leg,
:365). The C↔C tick/clockevents call cycle is represented by an
explicit tick-layer parameter (recorded Rust-representation
deviation; crates may not mutually depend).

`rust/kernel/time/tick`: `tick_device` (mode PERIODIC),
`tick_handle_periodic`/`tick_periodic` (the `tick_do_timer_cpu` gate,
`jiffies_lock`/`jiffies_seq` state, `tick_next_period += TICK_NSEC`,
`do_timer(1)`; the `update_wall_time`, `update_process_times` and
`profile_tick` legs are RECORDED FUNCTIONAL OBLIGATIONS — they need
the timekeeping/scheduler eras and are NOT faked),
`tick_setup_device`/`tick_setup_periodic`/
`tick_set_periodic_handler`, `tick_check_new_device`/
`tick_check_replacement` (curdev-null path).

`rust/arch/x86/kernel/hpet`: the MMIO substrate behind an
`HpetAccess` trait (host-testable like `IoApicAccess`), the
hpet_enable legs, `hpet_enable_legacy_int`, the ch0 clockevent object
+ `hpet_clkevt_set_state_periodic` FULL body + oneshot/shutdown/
set_next legs, per-channel boot_cfg capture + the sanitize/unknown-
bits warnings (loud). `hpet_print_config` is silent at default
loglevel (upstream gate).

`rust/arch/x86/kernel/time` (arch/x86/kernel/time.c):
`timer_interrupt` (`global_clock_event->event_handler(...)`), the
`global_clock_event` static, `hpet_time_init` orchestration.

`apic::ioapic` extensions: `MpIrq.irqflag` (raw MADT inti_flags),
`irq_is_level`/`irq_active_low` (io_apic.c:664-757 DEFAULT legs over
`isa_bus_not_pci`), `MpChipData` (entry, is_level, active_low,
isa_irq, irq_2_pin slots), the `ioapic_configure_entry` legs split as
`setup_msg_routing` (msg-fill onto the preconfigured bits) +
`mp_irqdomain_activate`/`mp_irqdomain_deactivate` (the per-pin
`__ioapic_write_entry` HIGH-first / mask-entry LOW-first orders),
`io_apic_modify_irq(io, data, masked, sync)` with the read-modify-
write + `io_apic_sync` dummy-read legs (`IoApicAccess::data_read`). `i8259`: `irq_pending` (IRR poll
port read).

## IDT upgrade (the F.7a recorded contract)

The device range 0x20..0xEB gates move from the `f7a_idt_ret` honest
intermediate to the payload's `f7c_irq_entries_start` block — upstream's
packed stub table (entry_64.S/idtentry.h:521-542: one 8-byte (IDT_
ALIGN) stub per vector: `.byte 0x6a, vector` + `jmp` common entry +
int3 fill), installed at the F.7a head-of-boot position (the trap_
init era). 0xEC..0xFF get the `f7c_spurious_entries_start` block → the
spurious path (EOI + counter; a non-Spurious system vector =
unimplemented sysvec era = explicit sentinel). The common entry
builds the real pt_regs frame (15 GP pushes + the pushed vector in
the ORIG_RAX slot, regs+120, per `DEFINE_IDTENTRY_IRQ`) and calls the
Rust glue `f7c_irq_entry(regs, vector)` → `x86_irq::common_interrupt`.
Handler execution uses the
interrupted boot stack (upstream `run_irq_on_irqstack_cond` IS-stack
switching is a later trap-era leg; boot stacks are sized for it,
recorded deviation — the HARDIRQ depth still increments).
`exception range 0x00-0x1F stays the F.7a halt intermediate (die()
era). Handler safety with IF=1 for the rest of the slice: touches
only statics + MMIO EOI; prints nothing.

## Explicitly NOT in F.7c (tracked, docs/inventory/08)

- `update_wall_time`/full timekeeping, `update_process_times`,
  `profile_tick`, hrtimers/hrtimer_run_queues, nohz/tick-sched.
- RCU dynticks (`rcu_irq_enter/exit`), vtime/irqtime accounting,
  `__do_softirq` body (the PENDING CHECK is real; a nonzero pending
  panics loud instead of silently skipping).
- the `calc_global_load` leg of `do_timer`.
- irq_thread/IRQF_SHARED handling/`proc` interfaces/`irq_fixup`/
  vector move cleanup; x2apic/IR/`CONFIG_IRQ_REMAP` chips;
  `spurious_interrupt`'s full ISR/IRR pr_emerg legs beyond EOI+count.
- the rest of `mp_irqdomain_*` (F.7b-live-2), ELCR (`CONFIG_EISA`
  legs), `unlock_ExtINT_logic` / virtual-wire / ExtINT fallback
  legs (unreachable in the golden shape — sentinel-guarded).
- IST stacks, NMI/#MC entries, `irqentry_enter/exit` state machines.

## Verification plan

- Host: per-crate cells — edge-flow ordering (ack-before-actions,
  kstat, no-action mask path, pending re-unmask), mult/shift golden
  pins (hpet events: freq 1e8 → the computed mult/shift/min-max
  ns; clocksource triple already DIFF-PASS), state machine
  transitions, time_after wrap at the INITIAL_JIFFIES epoch,
  hpet MMIO mock register-sequence assertions (the FULL periodic
  program incl. both CMP writes + legacy-route bit),
  configure/mask entry sequences, irq_pending port decode.
- Payload gates: after activate — RTE read-back {vector 0x30, edge,
  phys, unmasked}; after timer_irq_works — jiffies STRICTLY GREW
  beyond t1+4 (state, not log); rflags IF verified live at each
  transition (sti/cli legs); after `out:` — IF stays 1 while tsc-
  early + later windows run under live ticks; zero new log lines
  (the success path is silent upstream — L121..L122 adjacency is
  the regression gate, re-earned).
- Image + build record, own smoke (`ferrinux.meminfo`), matrix
  f7-c 20/20 with the documented bounded PIT-retry policy; any tick
  arithmetic/timestamp drift shows up there.

## Decisions & facts pinned this unit

- HZ=1000 is now PROVEN from the golden log itself: the jiffies
  max_idle_ns triple (1911260446275000 ns) is exactly
  clocks_calc_max_nsecs(mult 64e6<<… wait — mult = TICK_NSEC<<6 =
  64_000_000, mask 0xffffffff) only at HZ=1000; the crate pins
  CONFIG_HZ=1000 from the reference .config and now the arithmetic
  is a second, independent pin.
- QEMU HPET counter = 100 MHz (period 10 ns, the existing capability
  pin) — the F.7c hpet_enable reads it LIVE and the golden
  max_idle_ns 19112604467 validates the derivation end-to-end.
- 7.3.9 `legacy_pic->irq_pending` on a real 8259A is an IRR POLL of
  port 0x20 (not a cached value); startup_ioapic_irq's
  `was_pending` therefore reflects the free-running PIT — upstream
  behavior preserved verbatim.
- check_timer's timer is EDGE through the IOAPIC for this firmware
  shape (`irq_is_level` resolves the DEFAULT override to ISA→edge),
  so the `unmask_ioapic_irq` pre-leg is correctly NOT taken and the
  flow handler is `handle_edge_irq` (io_apic.c:858).
- EOI ordering for edge: the LAPIC EOI happens in the ACK leg
  (`handle_edge_irq` → `ioapic_chip.irq_ack` →
  `irq_chip_ack_parent` → `apic_ack_edge` → `apic_ack_irq` →
  `apic_eoi`) at handler ENTRY, not at exit (vector.c:1014-1025).
- `no_timer_check` returns 1 WITHOUT running the receipt — a real
  upstream escape hatch, implemented faithfully, never taken on the
  golden family (cmdline-gated).
