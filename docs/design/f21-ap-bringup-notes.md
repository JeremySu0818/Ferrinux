# F.21 — AP bring-up + per-CPU calibrate cluster (analysis notes, WIP)

Status: DESIGN ANALYSIS IN PROGRESS (started 2026-12-20, during the
f20a matrix). NOT yet FINAL — no implementation may start from this
file; the design doc `docs/design/f21-ap-bringup.md` lands when the
chain below is fully pinned and the decomposition fixed.

## Golden targets (m4096 line numbers)

- L149 `smp: Bringing up secondary CPUs ...` — CURRENTLY MODELED
  (mb24-era announcement at main.rs:14331; re-earn from real
  smp_init).
- L150 `smpboot: x86: Booting SMP configuration:` — MODELED
  (:14341); re-earn.
- L151 `.... node  #0, CPUs:      #1 #2 #3` — MODELED; the `#N`
  tokens are C's `announce_cpu()` printed AS EACH CPU KICKS
  (smpboot.c do_boot_cpu:1039) — re-earn as the live sequence.
- L152-L154 `calibrate_delay_direct() dropping max bogoMips
  estimate 3 = 9732998` / `estimate 1 = 8842902` / `estimate 4 =
  6379849` — ABSENT from the payload. Golden timestamps all
  0.027641 (AP-side sched_clock pre-stabilization artifact —
  values irrelevant to text comparison; the LINES sit physically
  after L151 in logbuf commit order = during bring-up).
  Producers: AP `start_secondary` -> `ap_calibrate_delay()`
  (smpboot.c:290, called at start_secondary :222-leg :283-290
  AFTER `check_tsc_sync_target()`): `calibrate_delay()` runs the
  DIRECT calibration when `calibrate_delay_is_known()` is FALSE
  (TSC not declared synchronized across sockets — the fixture
  path since the golden SHOWS the drops); the three lines are
  the drop-legs of the direct-calibration retry loop — ONE
  per-AP measurement history ⇒ three APs, values
  MEASURED (host-jiffy dependent): candidate PERMITTED-DRIFT
  class (like the TSC freq line) — the prefix token
  `calibrate_delay_direct() dropping max bogoMips estimate` +
  the estimate INDEX sequence must be structurally faithful;
  exact numbers cannot be golden-matched across boots
  (design-time decision: drift-class contract + invariants).
- L155 `smp: Brought up 1 node, 4 CPUs` — MODELED; re-earn
  (kernel/cpu.c smp_init tail; node/cpupair from live
  numa-online + num_online_cpus).
- L156 `smpboot: Total of 4 processors activated (32165.96
  BogoMIPS)` — ABSENT. C: kernel/cpu.c smp_init tail
  print total_lpj = sum of cpu_data(i).loops_per_jiffy — LIVE
  per-AP values ⇒ the BogoMIPS number is measurement-derived
  (drift class), the prefix byte-exact.
- L170-L174 mtrr quintet (`mtrr: your CPUs had inconsistent
  fixed MTRR settings` etc.) — ABSENT; producer
  `generic_select_cpu`/`mtrr_save_state`-vs-AP-CR对比 — belongs
  to the SAME AP era (needs per-CPU MTRR reads across REAL
  APs) — follow-on F.22 candidate (keep F.21 bounded).

## C chain (pinned, 7.3.9)

- `smp_init` (kernel/cpu.c) -> per possible cpu: `cpu_up` ->
  cpuhp state machine -> `CPUHP_BRINGUP_CPU` `bringup_cpu` ->
  `arch_cpuhp_kick_ap_alive` -> `smp_ops.kick_ap_alive =
  native_kick_ap` (smpboot.c:1081): checks
  cpu_present_to_apicid/phys_cpu_present_map (F16D3 state —
  LIVE), `mtrr_save_state()`, `per_cpu(fpu_fpregs_owner_ctx)`,
  `common_cpu_up` (create_idle_task fork — kernel_clone era!),
  `do_boot_cpu` (:1016): `start_ip =
  real_mode_header->trampoline_start(64)`, `initial_code =
  start_secondary`, `smpboot_control = cpu` (non-parallel path
  when !STARTUP_PARALLEL), `init_espfix_ap`, `announce_cpu`
  (the `#N` token), warm-reset vector setup (:1046-1059, gated
  x86_platform.legacy.warm_reset=1), `wakeup_secondary_cpu_
  via_init(apicid, start_ip, cpu)` (INIT + wait, SIPI vector
  start_ip>>12, SIPI again — default xapic driver; the
  x2apic driver's `wakeup_secondary_cpu_64` (direct 64-bit)
  applies iff x2apic active — FIXTURE: kernel x2apic state to
  be pinned: golden `x2apic enabled` census + the F.16d-3
  era's x2apic legs).
- AP side: `wakeup_start_secondary` trampoline
  (arch/x86/realmode/rm/trampoline_64.S) — arrives REAL mode
  (SIPI vector) → sets up temp page tables (init_top_pgt /
  ident) → long-jump → `secondary_startup_64_no_verify`
  (head_64.S) → verify_cpu, page-table swap, `start_secondary`
  (smpboot.c ~:230): `cpu_init()` (TSS/GDT/IDT per-cpu,
  old_rsp check), `fpu__init_cpu`,
  `rcutree_report_cpu_starting`, `early_percpu_clock_init`,
  `ap_starting` (notify_cpu_starting → cpuhp AP states),
  `check_tsc_sync_target()`, `ap_calibrate_delay()`
  (= calibrate_delay + cpu_data.loops_per_jiffy store,
  :213-224), `speculative_store_bypass_ht_init`,
  `lock_vector_lock` + CPU online + `set_cpu_online`, control
  CPU `check_tsc_sync_source` (smpboot.c ~:1143 poll_sync_state
  path), `notify_cpu_starting` on control side.
- `calibrate_delay` (init/main.c ~:1100-1180):
  `calibrate_delay_is_known()` (x86: cpu_data… TSC-known flag
  family) false ⇒ `calibrate_delay_direct(&lpj)` retry loop:
  on `calibrate_result > 1` overflow ⇒
  `printk "calibrate_delay_direct() dropping max bogoMips
  estimate %d = %lx"` + drop-largest-estimate-and-retry (up to
  CALIBRATE_DIRECT_RETRY=3?); needs LIVE JIFFY tick (payload
  HAS live HPET periodic clockevent + jiffies since F.7c — the
  F.17b era's lazy-jiffies window already consumes them).
- Fixture facts: TCG q35 smp4; APIC ids 0/2/4/6?? (the golden
  L151 token shape `#1 #2 #3`; F16D3 cpuid_to_apicid live —
  the kick targets come from it); TCG INIT/SIPI semantics =
  vCPU reset to 16-bit at vector<<12 (source-verify QEMU
  helper_apic_accept_irq cpu/lapic code — same method as the
  F.19 v11.1.4 pinning; payload TCG version to cite).

## Payload architecture questions (open, design-time)

1. Where does the payload's identity-map world meet the AP's
   16-bit reset world: SIPI vector → a payload-provided
   16-bit-aligned identity trampoline (asm; permissible per
   AGENTS exception class "unavoidable external interface")
   landing in the SAME identity page tables the boot stage
   runs (the payload's CR3 covers <4G 1:1? VERIFY — the boot
   pagetables era).
2. Per-AP `cpu_init`: TSS/GDT/IDT copies + per-CPU base setup
   in the payload's percpu era (MB18F_PERCPU state models
   per_cpu instances — the AP path must use the REAL percpu
   offsets).
3. Idle tasks: `create_idle_task` needs fork/kthreadd absent —
   faithful alternative = per-cpu idle task_struct minimal
   shape (the smpboot.c `tidle` uses: set_tsk_cpu? task_top_of_
   stack, thread.sp, stack allocation) — bounded shape ok?
   C's usage is narrow (idle->thread.sp + stack). Decide at
   design.
4. cpuhp states: the payload has no cpuhp state machine —
   do the golden lines require the state names? (No golden
   cpuhp lines observed — census at design.)
5. TSC-sync (check_tsc_sync_target/source): fixture TCG
   TSC-synchronized; C's control-target rendezvous prints
   NOTHING on success — model faithfully minimal (rdtsc
   measurements + no prints) or sentinel — design decision.
6. calibrate_delay_direct: port C's measurement loop
   (loop-driven jiffies sampling) verbatim; drop-leg prints
   with live estimate indices + measured values.
7. Ordering: the payload's current mb24 announcement trio +
   `Brought up` line must be DELETED and re-earned from the
   real flow (functional-first rule), re-earning the window
   regression (check_rcu_window's smpbringup anchors).

## Decomposition (proposal — design doc finalizes)

- F.21a: real LAPIC INIT/SIPI kick + 16→64 identity
  trampoline + AP entry + per-AP cpu_init-equivalent state +
  rendezvous + announce tokens LIVE (deletes the mb24
  announcements; no new golden lines YET — window re-earned).
- F.21b: per-AP calibrate_delay_direct (+ trio lines) +
  `Total of N processors activated` from summed lpj.
- F.21c: `smp: Brought up` re-earn + mtrr cluster (if the
  quintet's producers fit) — else F.22.
Decomposition is MY engineering decision per AGENTS (not a user
menu); depth is fixed by the golden census + C call graph.
