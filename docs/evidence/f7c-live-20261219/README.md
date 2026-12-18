# F.7c-LIVE — first live interrupts (2026-12-19)

Design: docs/design/f7c-first-live-irq-notes.md (leg-by-leg pinned plan).
Image: dist/ferrinux-mb1-x86_64.bin sha256
`976e735aaa2593b9c07a2248d7e88ac28303961b66a9468294ef85d2ab569816`
build record: build-record-f7c.json (milestone `f7c-live`).
Provenance note: an initial image `5142d1aa…` passed the identical
gate suite (matrix run 20/20, smoke RAN-TO-END — preserved under
matrix-f7-c-run1-prefmt/); `cargo fmt` then touched comment
alignment in ioapic.rs (panic-line metadata → different payload
bytes), so the image was RE-RECORDED from the fmt-clean source and
EVERY boot gate re-earned on `976e735a…` (matrix-f7-c/ and
smoke-m2048-flag.log below = the commit-matching run).

## What went LIVE (state, not logs)

- `hpet_enable` runs over the RUNTIME ACPI HPET table + MMIO: freq
  (`PERIOD` register → 100 MHz — the pinned QEMU capability stand-in
  RETIRED; the golden `max_idle_ns: 19112604467` line re-earns the
  derivation end-to-end), ID/`LEGESUP`, channel table + boot_cfg
  capture, cfg unknown-bit sanitization gates (loud sentinels), the
  counting check, `HPET_CFG |= HPET_CFG_LEGACY` with a read-back gate
  (`hpet-legacy-route`), and the ch0 clockevent registration:
  mult 429496730 / shift 32, min/max delta 1920/21474836451 ns,
  PERIODIC mode, `event_handler == tick_handle_periodic` (fn_addr_eq
  gate), `tick_do_timer_cpu == 0`, the FULL periodic hardware program
  (delta = 100000 cycles @ 100 MHz, both CMP writes, counter restart)
  — all STATE-gated after registration (sentinel `hpet-clkevt`).
- `global_clock_event = &F7C_HPET_EVT` — check_timer's top gate
  `if (!global_clock_event) return;` is now a REAL state check.
- `setup_default_timer_irq` → irq-core `setup_irq_first_action`:
  desc0 istate/irqd scrub, NO_BALANCING, startup against the REAL
  `no_irq_chip` (noop_ret → 0), check_irq_resend fresh-!PENDING 0;
  state gates `IRQS_STARTED` + `IRQD_ACTIVATED` + `!irq_disabled` +
  action flags == IRQF_NOBALANCING|IRQF_IRQPOLL|IRQF_TIMER.
- mp_irqdomain_alloc CHIP slice (pre-check_timer): MpChipData attr
  from the LIVE MADT override decode (EDGE/high), preconfigure
  (masks LEVEL only), irq_2_pin, ioapic_chip + handle_edge_irq bind.
- check_timer POST-PRINT legs (io_apic.c:2097-2125 + :2188):
  edge → the level `unmask_ioapic_irq` arm correctly NOT taken
  (`irq_is_level` false, no RESERVED-flags warns);
  `mp_irqdomain_deactivate` → RTE read-back == {masked-only};
  `vector_irq[0x30] = desc0`; `setup_msg_routing` +
  `mp_irqdomain_activate` → field-by-field RTE read-back {vector
  0x30, Fixed, physical, dest 0, edge, high, UNMASKED};
  `timer_irq_works`: the boot slice's FIRST `sti`, the TSC-capped
  pause (40 s @ CONFIG_HZ budget, PIT-ch0 udelay while the TSC sched
  clock key is still off this early), and the receipt
  `time_after(read_volatile(JIFFIES_64), t1 + 4)` — plus a STRICTLY-
  GREW state assertion on the counter consumed through the real
  pipeline (HPET ch0 + residual PIT pin2 edges → vector 0x30 →
  handle_edge_irq → EOI → timer_interrupt → tick_handle_periodic →
  tick_periodic → do_timer(1)); failure = loud `timer-irq-not-
  working` (the 8259A/virtual-wire/ExtINT fallback LADDER is a
  recorded unported leg); `disable_timer_pin_1` leg correctly NOT
  taken (token is a GATE); `out: f7c_sti()` + rflags.IF read-back.
- IDT upgrade: 0x20-0xEB gates → the packed per-vector stub table
  (`f7c_irq_entries_start`, 8-byte stride, `.byte 0x6a,vec` + jmp),
  0xEC-0xFF → `f7c_spurious_entries_start`; per-range gate
  verification in f7a_idt_install via `f7c_gate_target` (the F.7a
  `f7a_idt_ret` honest intermediate RETIRED for those ranges);
  common entry builds the 15-push pt_regs + pushed vector (ORIG_RAX
  slot regs+120) and calls the Rust glue. Delivery is PROVEN by the
  receipt above (the counter cannot move without the stubs firing).
- Later windows (tsc_init era 2, calibrating delay loop, mb30+) now
  run with IF=1 under live 1 kHz ticks — byte-identical output
  (matrix below), the jiffies_64 migration to the time-timer crate
  (F6D_JIFFIES_64 retired; sched-clock rides the TSC key).

## Host gates

- `cargo test --workspace` (from rust/): **727 passed / 0 failed**
  (119 suites; 681 at the F.7b-LIVE baseline → 727, +46 real cells
  across the F.7c era — the last +1 this session being the f7c_rte
  `modify_irq_mask_unmask_legs` cell). F.7c cell inventory:
  irq-core flow 9, softirq 2, clockevents 8, tick 2, time-timer 3,
  x86-hpet 8, x86-time 3, x86-irq 2, apic f7c_rte 7, i8259
  pending 2.
- clippy `--all-targets` CLEAN (0 warnings) on apic, clockevents,
  tick, softirq, irq-core, x86-irq, x86-hpet, x86-time, time-timer,
  i8259.
- Payload clippy budget held: `kernel-x86-64` generates EXACTLY the
  8 pre-existing warning sites (clippy-payload-sites.txt); the two
  transient new sites introduced mid-unit (a stranded doc comment
  from the jiffies migration, a `map_or(true, …)`) were fixed at
  source, not budgeted.

## Boot gates

- `tools/tests/run_matrix.sh f7c-live-b` on the commit-matching
  image: **pass=20 fail=0 (of 20)** (the pre-fmt run 1 on the
  semantically-identical bytes-earlier image was likewise 20/20).
  Retry ledger
  (attempts.txt): flag256 attempts=2 and flag512 attempts=2 (each
  ONE documented `pit-fail` TSC-calibration platform flake, raw logs
  preserved under attempts/), every other geometry first-try;
  final=reached-model on all 8 boots — the bounded PIT-retry policy,
  no checker or comparison weakened. All 20 comparison artifacts
  (matrix-f7-c/cmp-*.txt) are DIFF-PASS/all-PASS; the 8 raw boots are
  matrix-f7-c/{reg,flag}-*.log.
- Smoke (m2048 + `ferrinux.meminfo`): smoke-m2048-flag.log, RAN-TO-
  END. `..TIMER: vector=0x30 apic1=0 pin1=2 apic2=-1 pin2=-1` at
  0.104891, immediately followed by `clocksource: tsc-early` at
  0.110442 — the ~5.5 ms gap IS the timer_irq_works receipt pause
  (≥4 ticks @ 1 kHz, upstream-typical). L121..L122 adjacency holds
  with ZERO new lines; the F.7b→F.7c smoke delta is timestamps only.
- No timestamp drift class anywhere in the four golden memories with
  IF=1 through the later windows (all 16 flag-check comparisons +
  4 reg comparisons PASS unchanged).

## Honest status

Functional LIVE: the legs above. Explicit out-of-model (sentinels,
never silent): spurious delivery, softirq-pending-at-irq_exit,
hpet cfg/legacy failures, timer receipt failure (fallback ladder),
no_irq_chip-era sentinels, exception-range (0x00-0x1F) halt
intermediates. Tracked obligations (docs/inventory/08 F.7):
check_irq_resend actuation, update_wall_time, update_process_times,
profile_tick, broadcast actuation, __do_softirq body,
calc_global_load, spurious pr_emerg legs, full mp_irqdomain_*
(F.7b-live-2), pit_timer_init world, IST stacks, hpet_print_config
at verbose loglevel.
