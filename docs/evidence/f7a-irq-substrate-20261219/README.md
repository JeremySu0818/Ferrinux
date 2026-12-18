# F.7a — the interrupt substrate (real IDT install + real LAPIC enable)

Prepared 2026-12-19; **VERDICT 2026-12-19: matrix f7-a PASS 20/20**
(4 reg + 16 flag-checker boots across memory sizes 256/512/2048/4096;
every cmp PASS, 0 panic sentinels, all boot lines byte-identical on
every check; attempt log with the bounded PIT-flake retries in
matrix-f7-a/attempts.txt — max 5 attempts on one flag-checker, the
documented flake class, all PASS).

- Image: 7e116c06d884a789304ebfffd6d1724bdf6275b0037bef7e35258b07488ab6ae
  (dist/build-record-f7a.json, milestone F.7a).
- What is REAL here (the functional-first requirements): the payload
  now loads a genuine 256-gate IDT (4 KiB `.bss` table, gates packed
  through the frozen `gate_struct` encoding onto two real linked
  stubs) and runs the upstream-derived `setup_local_APIC()` state
  machine over the MADT-decoded LAPIC page — the FIRST real MMIO in
  the payload. Both installs are verified by STATE gates, never by
  log lines: SIDT (limit+base match the just-loaded table + all-256
  gate present/segment/target/IST assertions), and the LAPIC
  readbacks SVR (ENABLED + vector 0xFF), TASKPRI (0x10), LDR
  (1<<cpu at bits 24-31), LVT0/LVT1 (exact written values,
  branch-consistent); a stale ISR/IRR map is an EXPLICIT
  out-of-model detection (B-F7A-1), never a masked success. No new
  boot lines; both existing APIC lines stay byte-identical.
- Upstream fidelity (docs/design/interrupt-subsystem-notes.md):
  the LAPIC call rides apic_bsp_setup's exact position (apic.c:2347
  — after the "APIC: Switch…" print, before check_timer); the perf
  leg is a documented boot-time no-op (x86_pmu_initialized false);
  the xAPIC clean-boot path touches no MSRs; apic_extnmi==BSP
  default → LVT1 UNMASKED 0x400 on the BSP (the golden geometry);
  LVT0 lands MASKED-ExtINT 0x10700 (firmware reset masked +
  symmetric-IO branch).
- Deviations RECORDED (never claimed compatible): (1) the identity-
  mapped boot PD maps the LAPIC WB (upstream fixmap UC) — QEMU/KVM
  force MMIO semantics; the readback gates prove liveness; (2) the
  F.7a gates are DPL0 INTERRUPT-type with IST 0 onto two
  honest-intermediate stubs (exception range = deterministic halt;
  device range = complete drop-and-`iretq`) — upstream's per-vector
  types/DPL3/IST stacks/pt_regs dispatch are the recorded F.7c/F.8
  upgrade contract; interrupts stay `cli` for the whole slice, so
  NO gate is ever fetched in this era.
- Host gates (on the FINAL tree): workspace 637/0 (623 + 8
  apic_setup_tests + 6 idt_gate_tests — golden BSP write-ORDER,
  ExtINT/NMI branch legs, EOI-per-bit, FOCUS carry, LVR decode;
  golden 16-byte LE gate image, idt_ptr layout); NEW-crate clippy 0;
  payload clippy EXACTLY the 8-baseline.
- smoke/flag-256.log: single boot on the image — 0 panic sentinels;
  the readback gates passed LIVE (first-boot MMIO + SIDT);
  "APIC: Switch to symmetric I/O mode setup" + "..TIMER:
  vector=0x30 apic1=0 pin1=2 apic2=-1 pin2=-1" byte-identical;
  Memory: figures moved ONLY by the new substrate footprint (code
  +4K, bss +4K = the IDT table; reserved +8K, available −8K — the
  static-footprint precedent, no fold violations; all four
  flag-checkers rc=0 vs the golden m256 contract
  (smoke/check_*.txt)).
- stub-disassembly.txt: the linked ELF's real stub bytes
  (f7a_idt_fatal cli/hlt-loop; f7a_idt_ret `48 cf` = iretq) +
  the IDT_TABLE/setup_local_apic<F7aLapic> symbol presence.
- matrix-f7-a/: the 20-check boot matrix — 20 cmp-*.txt transcripts
  (cmp-reg-{256,512,2048,4096}, cmp-flag-{256,512,2048,4096} x
  {cmdline_logbuf,meminfo,rcu_window,zonemap}) + attempts.txt; run
  artifacts originally under /tmp/opencode/matrix-f7-a/, archived
  here on the verdict.
- F.7b inputs recorded meanwhile: matrix.c alloc = lowest-free-bit
  from 0x20 (window 0x20..0xea, FIRST_SYSTEM=0xeb); check_timer
  prints cfg->vector BEFORE its re-activation → the 0x30 is an
  earlier-boot assignment; the ftrace irq_matrix tracepoint oracle
  on the reference kernel is the F.7b derivation instrument (design
  note §Risks).
