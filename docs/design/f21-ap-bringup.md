# F.21 — AP bring-up + per-CPU calibrate cluster (FINAL design)

Landed units: none yet. This design finalizes the WIP analysis in
`docs/design/f21-ap-bringup-notes.md`. Decomposition (my engineering
decision per AGENTS, derived from the pinned call graph + golden
witnesses):

- **F.21a (this unit)**: REAL secondary-CPU bring-up — LAPIC
  INIT/SIPI over the live MMIO window, the legacy warm-reset vector
  CMOS/BDA writes, a 16→64 identity trampoline copied to a low
  memblock-reserved vector page, AP entry with APIC-ID→CPU lookup,
  per-AP call-in/online bookkeeping in live state, the TSC
  synchronization rendezvous (target/source, silent on pass), the
  `smp: Bringing up` / announce / `Brought up` lines RE-EARNED from
  the live sequence (the mb33 announcement trio is deleted), and
  fail-loud sentinels on every divergent leg. NO new golden lines —
  the five-line smpbringup window is re-earned byte-exact.
- **F.21b (next)**: the AP-side `calibrate_delay_direct` trio
  (golden m4096 L152-L154) + `impress_friends`
  `smpboot: Total of 4 processors activated (%lu.%02lu BogoMIPS)`
  (L156) from summed LIVE per-CPU lpj; extends the harness drift
  contract to the measurement-dependent drop-line family (values AND
  count are convergence-dependent — permitted-outcome comparison,
  byte-exact prefix tokens). This is the recorded B-33-2 leg.
- **F.22 (later, already recorded frontier)**: the mtrr quintet
  (L170-L174) + the mtrr_state save consumed by
  `mtrr_save_state()` (see §4 honest-absence).

## 1. Golden targets and the commit-order resolution

Golden m4096 (reference-m4096-boot.log):

- L149 `smp: Bringing up secondary CPUs ...` — `smp_init`
  (kernel/smp.c:1123, `pr_fmt` = "smp: "). KEPT as-is (already a
  faithful single record at the right slot) but now the opener of
  the REAL era.
- L150 `smpboot: x86: Booting SMP configuration:` — `announce_cpu`
  (smpboot.c:954-990) first-token leg.
- L151 `.... node  #0, CPUs:      #1 #2 #3` — announce_cpu node
  header + BSP padding + one `#N` token PER KICK
  (do_boot_cpu:1039 calls announce_cpu before the wakeup).
- L152-L154 `calibrate_delay_direct() dropping max bogoMips
  estimate <idx> = <value>` ×3 — F.21b (init/calibrate.c:34-175,
  drop prints :139/:145 KERN_NOTICE; values host-noise).
- L155 `smp: Brought up 1 node, 4 CPUs` — smp_init completion
  (kernel/smp.c:1129-1131) from `num_online_nodes()`/
  `num_online_cpus()` — payload: LIVE online count.
- L156 `smpboot: Total of 4 processors activated (32165.96
  BogoMIPS)` — `impress_friends` (smpboot.c:784-802) via
  `native_smp_cpus_done` (:1278-1284) — F.21b.

**Commit-order resolution (settled)**: the reference build has
`CONFIG_HOTPLUG_PARALLEL=y` (verified in
`/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config`).
`bringup_nonboot_cpus` (kernel/cpu.c:1870-1882) →
`cpuhp_bringup_cpus_parallel` (:1830-1867): `arch_cpuhp_init_parallel_bringup`
(x86 gate smpboot.c:1202-1214, passes whenever
`x86_cpuinit.parallel_bringup` — default true, x86_init.c:136 —
sets `smpboot_control = STARTUP_READ_APICID`), then
KICK-PHASE `cpuhp_bringup_mask(mask, ncpus, CPUHP_BP_KICK_AP)`
(ALL THREE KICKS sequentially, no inter-kick waits ⇒ tokens
`#1 #2 #3` land adjacently) followed by WAIT-PHASE
`cpuhp_bringup_mask(..., CPUHP_ONLINE)` (APs' calibrate drops
commit only in this phase ⇒ golden's node line precedes the drops
✓). The AP derives its CPU number from its OWN APIC ID
(head_64.S:235-290 `.Lread_apicid*`: `STARTUP_READ_APICID` → APIC
ID reg read `>>24` → cpu lookup). This is the model the payload
implements.

## 2. C chain (pinned 7.3.9)

- `smp_init` kernel/smp.c:1116-1134 (Bringing up → bringup_nonboot_cpus
  → Brought up → smp_cpus_done).
- `native_kick_ap` smpboot.c:1081-1121: `apicid =
  apic->cpu_present_to_apicid(cpu)` (F16D3 `cpu_to_apicid` LIVE);
  `!test_bit(apicid, phys_cpu_present_map)` guard (F16D3
  `phys_cpu_present_map` LIVE); `mtrr_save_state()` (§4);
  `common_cpu_up` (idle-task creation — §6 deviation);
  `do_boot_cpu`.
- `do_boot_cpu` smpboot.c:1016-1081: `start_ip =
  real_mode_header->trampoline_start` (xAPIC driver: no
  `wakeup_secondary_cpu_64` — golden has NO x2apic-enable line, the
  fixture stays xAPIC → the RM-trampoline path);
  `initial_code = start_secondary`; `smpboot_control = cpu` only in
  the NON-parallel leg (:1031-1032, `!(smpboot_control &
  STARTUP_PARALLEL_MASK)` — NOT this fixture, it is already
  STARTUP_READ_APICID); `init_espfix_ap` (leg, §6);
  `announce_cpu(cpu, apicid)` :1039; warm-reset block :1044-1056
  (`x86_platform.legacy.warm_reset = 1`, platform-quirks.c:13):
  `smpboot_setup_warm_reset_vector(start_ip)` (:139-150, CMOS 0xf ←
  0xa, `*((u16*)0x469) = start_eip>>4; *((u16*)0x467) = start_eip &
  0xf` — TRAMPOLINE_PHYS_{LOW,HIGH} = 0x467/0x469, apic.h:575-576)
  + ESR clear/read; `smp_mb()`; wakeup-method dispatch :1067-1073
  → `wakeup_secondary_cpu_via_init` (no `_64` on the fixture).
- `wakeup_secondary_cpu_via_init` smpboot.c:868-953:
  `send_init_sequence` (:843-865: maxlvt ESR paranoia,
  `apic_icr_write(APIC_INT_LEVELTRIG|APIC_INT_ASSERT|APIC_DM_INIT,
  apicid)` + `safe_apic_wait_icr_idle`, `udelay(init_udelay)`,
  deassert write + wait); `mb()`; `num_starts =
  APIC_INTEGRATED(boot_cpu_apic_version) ? 2 : 0` (QEMU LVR version
  0x10/0x14 → integrated; the payload's F.7a era already READ the
  live LVR); SIPI loop ×2 (:897-940): ESR clear/read,
  `apic_icr_write(APIC_DM_STARTUP | (start_eip >> 12), apicid)`,
  `udelay(300|10)` (init_udelay==0 ⇒ 10 — `smp_set_init_udelay`
  :823-839: AMD family 0xF ⇒ **init_udelay = 0**),
  `send_status = safe_apic_wait_icr_idle()`, `udelay(200|10)` (⇒10),
  `accept_status = apic_read(ESR) & 0xEF`, break on error; post-loop
  `pr_err("APIC never delivered???")` /
  `pr_err("APIC delivery error (%lx)")` arms (:946-950); `native_kick_ap`
  tail :1128-1130 `smpboot_restore_warm_reset_vector` (CMOS 0xf ← 0,
  `*((u32*)0x467) = 0`).
- `apic_icr_write` (asm/apic.h): `apic_write(APIC_ICR2, apicid<<24)`
  then `apic_write(APIC_ICR, cfg)`.
- `start_secondary` smpboot.c:~229-300: `cpu_init(); fpu__init_cpu();
  rcutree_report_cpu_starting; early_percpu_clock_init;
  ap_starting(); check_tsc_sync_target(); ap_calibrate_delay()`
  (:213-224: `calibrate_delay()` + `cpu_data(cpu).loops_per_jiffy =
  loops_per_jiffy`, called :290) — calibrate = F.21b.
- `check_tsc_sync_target` tsc_sync.c:432-...: `unsynchronized_tsc()`
  abort (fixture: TSC is the live clocksource, not unstable ⇒
  continue); `tsc_store_and_check_tsc_adjust` — X86_FEATURE_TSC_ADJUST
  (CPUID.1:EBX[0]) is ABSENT on qemu64 ⇒ store-check returns without
  skipping; `tsc_clocksource_reliable` false; then
  `smp_call_function_single(cpu0, check_tsc_sync_source, cpu, 0)` +
  `atomic_inc(&start_count)` / wait `!= 2` rendezvous +
  `check_tsc_warp(loop_timeout(cpu))` (loop_timeout :340-343:
  single-thread core ⇒ 20) + `atomic_inc(&stop_count)`/wait +
  reset. `check_tsc_sync_source` (:355-430, runs on the BSP):
  test_runs = 1 (no TSC_ADJUST); start/stop rendezvous, the SHARED
  warp measurement, `nr_warps == 0` ⇒ silent pass (pr_debug only);
  failure arms = pr_warn trio + mark_tsc_unstable (OUT OF MODEL:
  sentinel, §5).

## 3. QEMU 11.1.4 semantics (pins)

- Secondary vCPUs park halted at reset:
  `cs->halted = !cpu_is_bsp(cpu)` (target/i386/cpu.c:9528,
  `x86_cpu_reset_hold`).
- Guest ICR write dispatch: `apic_write` case 0x30 (hw/intc/apic.c
  ~:981-996): `icr[0] = val; dest = (icr[1]>>24)&0xff;
  apic_deliver(dest, dest_mode=bit11, delivery_mode=bits8-10,
  vector=bits0-7, trig=bit15, level=bit14, shorthand=bits18-19)` —
  C's exact bit encodings land on QEMU's exact dispatch. SIPI
  vectors are NOT range-checked by QEMU (the 8..15 constraint is the
  Intel spec + real HW; the payload obeys it anyway).
- `APIC_DM_INIT` with assert (level=1, trig=1) falls through to
  `apic_bus_deliver` → `cpu_interrupt(CPU_INTERRUPT_INIT)`
  (apic.c:271-277); level=0,trig=1 = the falling edge = arb-id reset
  only (apic.c:676-686).
- `APIC_DM_SIPI` → `apic_startup(s, vector)` (:631-634) →
  `apic_sipi` (:636-643): the `wait_for_sipi` gate means the SECOND
  SIPI is ignored (no double-boot) — matching C's ×2 loop.
- SIPI arrival state: `cpu_x86_load_seg_cache_sipi`
  (target/i386/cpu.h:2677-2689): `eip = 0`, CS `selector =
  vector<<8`, `base = vector<<12`, `halted = 0` — the AP starts at
  PHYSICAL `vector*0x1000`, real mode, paging off.
- INIT is a full state reset: after the INIT-SIPI sequence the AP's
  GDTR/IDTR base + limit and CR3 read **0** (QEMU `cpu_state_reset`
  on `CPU_INTERRUPT_INIT`; the `-d int` register dump confirmed
  `GDT= 0 0`, `CR3=0`, `EFER=0x100` post-arrival). The blob is
  therefore responsible for `lgdtl`/`lidtl`/`mov %cr3` ITSELF before
  any protected-mode transition — it cannot assume the BSP's tables
  survive into the AP. (The first-boot #GP(0x10)/#GP(0x08) family
  was the blob's slot reads hitting GDTR=0 because a shifted-
  selector bug based DS at 0xe0000 — see §5.1.)
- Empirical overmatch: the golden's own Linux boot on this exact
  QEMU/machine IS the behavioral proof that the C ICR sequence
  brings the three parked vCPUs up.

## 4. Honest-absence register (F.21a scope boundaries)

- `mtrr_save_state()` (mtrr.c:601-610, gate
  `mtrr_enabled() && mtrr_state.have_fixed`): the gate inputs are
  the mtrr_state era (F.22, already recorded frontier — the quintet
  witnesses its behaviour). F.21a does NOT fake the gate; the leg is
  deferred WITH the F.22 unit that owns the state + the per-AP MSR
  consumption. Inventory 08 records the deferral explicitly. No
  golden line in THIS window depends on it (it saves state).
- Idle tasks: `common_cpu_up`→`create_idle_task` (kernel_clone era)
  and the `tidle` uses (`idle->thread.sp = task_pt_regs`, per-cpu
  `cpu_current_top_of_stack`) have no scheduler behind them yet.
  The payload pre-allocates real per-AP boot stacks at link time
  (the C `boot_stack` analogue for the `start_secondary` window) —
  recorded deviation; the cpuhp/idle-thread machinery is a later
  frontier (no golden line depends on it here).
- `init_espfix_ap` (do_boot_cpu:1035): builds the espfix TSS/TS
  descriptors per CPU — TSS/GDT-per-CPU machinery; the payload AP
  loads the SHARED boot GDT, NO per-CPU TSS, and never `ltr`s
  (TCG double-`ltr` of one descriptor would fault; nothing on the
  AP path needs a TSS while exceptions cannot occur and interrupts
  stay disabled). Recorded deviation.
- AP `cpu_init` legs (TSS, per-CPU GDT/IDT, `cpu_tss_rw`,
  `cpu_gdt_rw`, espfix, doublefault), `fpu__init_cpu`,
  `rcutree_report_cpu_starting`, `early_percpu_clock_init`,
  `ap_starting` (cpuhp AP states), `speculative_store_bypass_ht_init`,
  `cpu_init` CR4.MCE/OSXSAVE programs: absent — the AP rendezvous
  model runs with interrupts disabled and halts after online;
  `check_tsc_sync_target` + (F.21b) `ap_calibrate_delay` are the
  functional legs this unit implements. Fail-loud sentinels guard
  every leg that DOES run.
- tsc_sync failure arms (`Measured %Ld cycles TSC warp`,
  `mark_tsc_unstable`, TSC_ADJUST compensate retry): warp detected
  ⇒ `panic_model_f21` sentinel (the golden family passes; TCG TSCs
  are synchronized).
- cpuhp state machine / per-CPU hotplug threads /
  `CPUHP_BP_KICK_AP`-`CPUHP_ONLINE` state walks: the payload models
  the kick/wait PHASES + the AP call-in/online bookkeeping directly
  (the observable print inputs). No golden line names a cpuhp state.

## 5. Payload design (F.21a)

### 5.1 Trampoline era

- New `global_asm` blob, section `.tramp` (new link.ld output
  section, loadable, contiguous — the Rust-side size gate enforces
  `blob_len <= 0xF00`): `.code16` SIPI entry + `.code32` PM32 leg +
  `.code64` long entry in ONE section. The copy base is NOT a
  placement constant — see §5.5 (the page is memblock-ALLOCATED at
  the `reserve_real_mode` era, RUNTIME-CHOSEN, top-down under the
  1 MiB realmode limit; on the fixture it lands at 0x9e000 on
  m4096). The blob is POSITION-INDEPENDENT WITHIN ITS PAGE: every
  blob-internal reference is the base (`%ebp` = SIPI CS `<< 4`) plus
  a label difference; references to image-resident objects (the
  payload GDT via the blob's own gdtr, the Rust AP entry points, the
  stacks) are link-time ABSOLUTE (those objects do not move).
- `%ebp = CS << 4` is established FIRST after the C-parity segment
  loads (`movw %cs,%ax` → `%ds/%es/%ss` → THEN `shll $4,%eax` →
  `%ebp`): the segment loads must consume the UN-shifted selector —
  shifting first leaves 0xe000 (the shifted low half of vector 0x9e)
  in `%ax` and bases DS/ES/SS at 0xe0000, so the gdtr/idtr/CR3 slot
  reads fetch ROM-area garbage (observed: GDT base 0, CR3 0, then
  #GP at the ljmp). C loads the segments before any arithmetic
  (trampoline_64.S:67-70).
- Mode transitions use C's EXACT `ljmp` form via RUNTIME-PATCHED
  inline template bytes, NOT an indirect far branch. LLVM's
  integrated assembler omits the 66h operand-size prefix on
  `ljmpl *(%ebx)` in `.code16` (encodes m16:16 — selector at
  `[ebx+2]` — observed #GP), so both transitions carry a `.byte`
  template the blob self-patches with `base + target` (the
  `real_mode_relocs` 32-bit-linear fixup analogue,
  realmode/init.c:126-133), then REACHES the fresh bytes with a
  relative `jmp` (the `jmp` terminates the QEMU TCG translation
  block, so the new TB is translated AFTER the patch store retired):
  - `.code16` → PM32: `66 ea imm32 sel16` (jmp ptr16:32 — the 66
    forces the 32-bit offset; in 16-bit mode a bare `ea` is
    ptr16:16), selector **0x08** = the 32-bit CODE descriptor
    (payload GDT descriptor[1], C's `__KERNEL32_CS`; 0x10 is the
    L=1 64-bit segment and is ILLEGAL as a far-branch target while
    LMA=0 — paging is still off here).
  - `.code32` → long: bare `ea imm32 sel16` (NO 66h — in 32-bit mode
    the prefix flips the offset to 16 bits; observed: QEMU read the
    selector 0x0009 straddling the patched immediate → #GP(0x08)),
    the immediate starts at +1; selector **0x10** = the L=1 64-bit
    CODE descriptor (payload GDT descriptor[2], the same selector the
    boot CPU entered long mode through; legal now that LMA=1). The
    C trampoline is stackless through both transitions, so ours is
    too (the vector page is shared by all APs; no reloc-time target
    exists for a pushed return).
- Sequence mirror: cli; wbinvd; segment loads; `%ebp = base`; page-
  relative scratch `esp = 0xFC0` (never pushed onto — the
  transitions are stackless; the C `rm_stack` analogue); `lgdtl`/
  `lidtl` the blob's own gdtr (payload_gdt limit/base) + a zeroed
  idtr (an AP exception → triple fault = the fail-loud arm); long-
  mode CPUID check (entry32 LM-bit leg); CR4.PAE; CR3 = the BSP's
  LIVE CR3 read from a blob slot (the BSP fills it after the copy;
  install gates the high dword to 0 for the code16 32-bit load — the
  fixture fact F.12a D10: the decompression stub's flat identity map
  stays live through the whole payload boot, CR3 never reloaded; the
  payload's OWN early_pgtable is NOT usable — its builder never ran
  on this image, the .bss pages are zero); EFER.LME; the PM32
  transition; flat segments 0x18; CR0 = PG|PE (0x80050033); the long
  transition; then `.code64` reads the APIC ID (`APIC_ID >> 24`, the
  head_64.S `.Lread_apicid_mmio` analogue, lapic base from a blob
  slot the BSP fills after the copy — the `real_mode_header` fixup
  analogue), switches to the per-APIC-ID-`& 3` scratch stack, calls
  `f21_ap_early(apicid)`, then swaps to the per-CPU boot stack
  (`F21_AP_STACKS + cpu * 0x4000`) and jumps `f21_ap_entry`.
- The two stack arrays (`F21_AP_STACKS`, `F21_AP_SCRATCH`) are
  `#[repr(align(4096))]` newtype wrappers (with `#[allow(dead_code)]`
  — the blob's `movabsq` is the consumer): a plain `u8` array is
  align-1, so the blob's `movabsq $F21_AP_STACKS` target can be
  misaligned and the slot top is not 16-byte aligned (observed: an
  odd rsp). 4 KiB alignment fixes both.

### 5.2 Live state (`F21_AP_STATE`-style statics, .bss)

- `f21_callin: [AtomicU8; 4]` (value 1 = alive; 0xA5 = poison —
  the AP never prints, a divergent AP poisons, the BSP renders the
  sentinel at the wait);
- `f21_online: AtomicU64` (the LIVE online mask — bit N = CPU N
  online; bit 0 set at init = the BSP);
- tsc-sync mailbox: `f21_sync_start_count/stop_count: AtomicU32`,
  `f21_sync_test_runs: AtomicU32`, `f21_sync_nr_warps: AtomicU32`,
  `f21_sync_max_warp: AtomicU64`, `f21_sync_last_tsc: AtomicU64`,
  `f21_sync_wd_tsc: AtomicU64` (the C `wd_tsc` mailbox),
  `f21_sync_req: [AtomicU32; 4]` + `f21_sync_done: [AtomicU32; 4]`
  (the `smp_call_function_single(cpu0, check_tsc_sync_source)`
  substitution: the AP raises the request, the BSP serves it in the
  wait loop — SAME cpu, SAME code);
- per-AP stacks: `f21_ap_stacks: [[u8; 16384]; 3]` (.bss; the
  C-`boot_stack` analogue — recorded deviation §4).

### 5.3 Kick side (BSP) — `f21_bringup_secondary_cpus()`

Order per §1 (parallel phases): for cpu ascending over
`cpu_present` minus cpu 0: `cpu_to_apicid`/
`phys_cpu_present_map` guards (sentinel on BAD/absent = C's
pr_err-abort arms); announce CPU token (phase 1 record set —
see 5.4); warm-reset-vector setup (REAL `outb 0x70/0x71` CMOS diag
write + the 0x467/0x469 BDA writes; the payload already owns a
port-IO provider); ESR clear+read (lapic provider);
`send_init_sequence` (assert/udelay(0)/deassert, ICR-idle waits —
the `apic` crate gains `send_init_sequence` +
`wakeup_secondary_cpu_via_init` + `apic_icr_write` +
`APIC_INT_ASSERT/APIC_DM_STARTUP` constants, host-tested against
the exact MMIO trace); warm-reset restore (CMOS 0 + BDA zero)
mirroring :1128-1130 (per-kick, counter semantics: C's counter
pairs setup/restore per kick).
`APIC_INTEGRATED` from the LIVE LVR version (the F.7a read);
non-integrated (`num_starts = 0`) = sentinel (no SIPI can land).
`udelay`: the C `__const_udelay`/`delay_tsc` formulas over the LIVE
`loops_per_jiffy` + `rdtsc` (delay_fn = delay_tsc since the F.17b
leg).

### 5.4 Print side (re-earn, byte-exact)

- `"smp: Bringing up secondary CPUs ..."` — unchanged record (the
  smp_init leg stays where mb33 placed it).
- Header record `"smpboot: x86: Booting SMP configuration:"` +
  the node-line record composed EXACTLY as C's cont chain renders
  it (`.... node ` + `pad(node_width - digits(0))` + `#0` +
  `, CPUs:  ` + `pad(width + 1)` + per-cpu `pad(width -
  digits(cpu))` + `#cpu`). F.21a emits it once the kick phase
  completes (no AP prints exist yet ⇒ identical commit position to
  C's cont flush which lands before any AP record — golden L150/
  L151). F.21b VERIFIED-AT-LANDING: no move was needed — the AP
  calibrate records can only be emitted after the cpuhp release,
  which happens strictly in the WAIT phase, so the kick-phase-end
  commit is already before the first AP drop record (the order
  node-line → drops → Brought-up is structural, not a race; the
  code comment at the commit site records the contract). The
  announce
  TOKENS must still be generated per-kick (the loop drives them);
  only the commit is deferred — the composition consumes the same
  per-kick `#N` sequence, so a CPU that fails to kick correctly
  still renders C's partial cont behaviour via the sentinel path.
- `"smp: Brought up %d node%s, %d CPU%s"` — `nnodes` from
  `acpi_topology()` (unchanged input), `ncpus` =
  `f21_online.count_ones()` AFTER the wait phase (LIVE; must equal
  the possible count — drift ⇒ sentinel).
- The mb33 gate block (nr_cpus/maxcpus/possible_cpus/nosmp →
  panic), the tmigr line, and the endstate 4-CPU/1-node check stay.

### 5.5 Vector-page placement (superseded the fixed-0x9000 plan)

The first-boot matrix gate `memline-totalram-fold` (F.4d) forced the
placement to the C position: the page + the unconditional
`memblock_reserve(0, SZ_1M)` blanket arrive via
`f21_reserve_real_mode()` (the `reserve_real_mode` port,
realmode/init.c:47-69) called from `mb5c_memory_accounting` at the C
setup_arch position `x86_platform.realmode_reserve()` (setup.c:1136)
— AFTER `e820__memblock_setup` (so the memory list is populated and
`alloc_range` can find the top-down free page under the 1 MiB
realmode limit, x86_init.c:74) and BEFORE `reserve_initrd` (:1185).
This is load-bearing: a KICK-TIME reservation (the first attempt)
mutates the memblock ledger AFTER the buddy model folds `totalram`
and breaks the `totalram == mb45f_totalram_base(memory, reserved)`
fold identity (observed: +143 pages on the m4096 gate). C's
`reserve_real_mode` runs before mm_init/buddy init for exactly this
reason. The page + blanket merge into one `[0, 1 MiB)` ledger entry
(`RegionList::add`'s union pass = `memblock_merge_regions`) — C's
exact final state. KHO (`memblock_clear_kho_scratch`) is out of
model. `f21_install_trampoline` (kick time) only COPIES the blob to
the pre-allocated page (read-back gate on first/last byte + both
slots), pokes the LAPIC-base + CR3 slots, and re-gates the range; a
zero page (`tramp-not-reserved`) means the reservation era never
ran. The endstate gate re-reads the reservation is still live.

### 5.6 AP side — `f21_ap_early` / `f21_ap_entry`

`f21_ap_early(apicid) -> cpu`: reverse-lookup
`F16D3_STATE.cpu_to_apicid` (the F16D3 `STARTUP_READ_APICID` map;
unresolvable ⇒ poison the global `F21_POISON` slot + `halt_forever`
— the apicid cannot be mapped to a cpu so there is no per-cpu slot
to mark); `f21_ap_entry(cpu)`: bounds-guard (`cpu == 0 || cpu >= 4`
⇒ poison + halt); `f21_callin[cpu] = 1` (the `start_secondary`
ALIVE store); SPIN `f21_callin[cpu] < 2` (the `cpuhp_ap_sync_alive`
release wait — see §5.7, this is the serialization that makes the
shared tsc_sync counters safe); then the TSC-sync target leg — the
gates (`unsynchronized_tsc` false, TSC_ADJUST ABSENT via CPUID.1:
EBX[0], `tsc_clocksource_reliable` false) are re-derived with the
SAME inputs as the F.6b era and a drift on any of them is a fail-
loud sentinel (never a silent skip); the rendezvous
(`f21_sync_req[cpu]` raise → `f21_sync_start++` → wait `== 2` →
`f21_check_tsc_warp(20)` → `f21_sync_stop++` → wait `== 2` → reset);
warp observed ⇒ `panic_model_f21("sync-warp")` (the C
retry/pr_warn/mark_tsc_unstable arms are out of model); then the
F.21b hook (`ap_calibrate_delay` slots HERE, after sync, before
online); `f21_online.fetch_or(1 << cpu)`; `halt_forever` (the AP
runs with interrupts never enabled).
- `f21_check_tsc_warp` reproduces C's `sync_lock` critical section
  (prev LOAD → rdtsc → mailbox STORE as one unit) with a
  **CAS-retry loop, and the order is load-bearing**: C reads `prev`
  BEFORE `now`, so `prev` is always a TSC read retired strictly
  before mine and `prev <= now` holds on any monotonic clock. A bare
  `swap` (which reads `now` first) lets a peer's later read land as
  `prev > now` — a FALSE warp (observed `sync-source-warps 0x9d9b`,
  ~15 µs of cross-CPU skew). The CAS-retry mirrors the spin lock's
  semantics exactly (`compare_exchange(prev, now)`; retry on
  contention).

### 5.7 Wait side (BSP) — phase 2

Per cpu over `cpu_present` minus cpu 0: FIRST spin
`f21_callin[cpu] >= 1` (ALIVE — the `cpuhp_ap_sync_alive` control
side; the release MUST follow the alive report: releasing early
DEADLOCKS, not merely races — a not-yet-SIPI-arrived AP later stores
`f21_callin[cpu] = 1` OVER the release value, then spins for `>= 2`
while the BSP spins for the online bit; observed
`wait-online-timeout 0x1` with every announce token printed). THEN
`f21_callin[cpu] = 2` (the `SYNC_STATE_SHOULD_ONLINE` release).
Then loop: serve `f21_sync_req[cpu]` by running
`f21_check_tsc_sync_source` (C verbatim legs, the BSP being cpu0 =
the C `cpumask_first(cpu_online_mask)` target — the call-function
queue itself is not modelled, §4); poll poison → sentinel; poll the
online bit; deadline of LIVE TSC (`tsc_khz` known since the F.6b
era) → `panic_model_f21("wait-callin-timeout"/"wait-online-timeout")`
(an infinite wait would silent-hang — fail loud instead).

### 5.8 Sentinels

`panic_model_f21(what: &[u8], detail: u64) -> !` (the F.20 pattern:
`FERRINUX-PANIC-MODEL f21: <what> <hex>` + halt). Arms: apicid
guard, phys_present guard, non-integrated APIC, ICR delivery
error (`send_status|accept_status` — C's pr_err arms), ICR-idle
timeout, AP poison (callin lookup/sync warp), wait-online timeout,
vector-page admission, trampoline copy readback, endstate
`online != possible` drift. All OUT of the golden path. F.21b
adds: `calib-no-bsp-lpj` (the bring-up-entry snapshot found the F.6b
global zero) and `impress-lpj-missing` (an ONLINE cpu whose F21_LPJ
slot never stored — the functional gate never lets a bogus Bogomips
sum print).

### 5.9 F.21b — the AP-side calibrate cluster (LANDED)

- **Position**: `f21_ap_calibrate_delay(c)` sits exactly where C's
  `ap_calibrate_delay()` does — after `check_tsc_sync_target`,
  before the online bit (start_secondary :283→:290). The
  impress_friends record lands after `Brought up` inside the mb33
  window (= `native_smp_cpus_done` position, smpboot.c:1278-1284).
- **Legs (verbatim ports, all LIVE state)**:
  `delay_read_timer` = rdtsc (delay_fn==delay_tsc era; the C
  early-0 return is structurally unreachable); jiffies =
  `f7c_jiffies()` volatile over the crate's `JIFFIES_64` — LIVE
  because BSP interrupts have been enabled since the check_timer
  `out:` sti era (the load-bearing fact: the AP's calibration
  busy-waits on BSP-driven tick advance, exactly as in C where
  smp_init runs with local irqs on); `time_before_eq` = the wrap-
  safe i64 compare.
  `calibrate_delay()`'s leg order collapses to
  `calibrate_delay_is_known → calibrate_delay_direct → converge`
  because (a) per-cpu cpu_loops_per_jiffy is fresh-0 per AP,
  (b) `preset_lpj` is structurally 0 (`lpj=` is an F.6b sentinel),
  (c) the global `printed` bool is TRUE on the APs (boot-era L128
  witness) which suppresses every announce/BogoMIPS print — the APs
  contribute ONLY the direct-calibration family records.
  `calibrate_delay_is_known` (tsc.c:1567): constant_tsc = LIVE
  CPUID.80000007H:EDX[8], tsc_unstable structurally false (every
  setter sentinel'd); the golden drop lines are the witness that
  the fixture fails the constant_tsc gate (else the goldens' own
  APs would have reused cpu0's lpj and printed no drops).
  `calibrate_delay_direct` (calibrate.c:37-170) verbatim: the 5×
  double-sampled retry, the 12.5% window, the mean/`>>3` drop loop
  emitting the exact `dropping (min|max) bogoMips estimate %d =
  %lu` family, the TSC-wrap-around ignore notice, and the
  count==1-fails quirk (C's while-loop cannot validate a lone
  estimate — ported). Fallback `calibrate_delay_converge`
  (calibrate.c:183-251) fully implemented (the heavy-noise leg is
  real baseline behaviour; `__delay` = the delay_tsc wait
  `f21_delay_tsc`, LPS_PREC 8, the recalibrate retry leg).
- **State**: `F21_LPJ[cpu]` = `cpu_data(cpu).loops_per_jiffy` (and
  the never-reread per-cpu cpu_loops_per_jiffy — no re-calibration
  exists); cpu0's slot is the start_kernel snapshot (`boot_cpu_data.
  loops_per_jiffy = loops_per_jiffy`) taken at the bring-up entry
  BEFORE any AP overwrites the global; `F21_LPJ_GLOBAL` mirrors the
  global `loops_per_jiffy` (last-writer-wins, C plain-global
  semantics; `f21_udelay` consumes it). impress sums the F21_LPJ
  slots over the LIVE online mask (gate: panic on any zero slot) and
  renders with the crate's `bogo_split` (identical C formula) +
  `dec_pad0` (%02lu).
- **Concurrency (first multi-CPU print era)**: `printk_cpu_lock()`
  — one cpu spin lock around store+console-flush in `printk_emit`
  (C: logbuf lock + console_lock; the tick handler never logs so
  no same-cpu re-entry; AP halts only after its last record
  retires). The failed-estimate 2-line message is ONE record with
  an embedded newline — the crate's `record_print_text` renders a
  per-line prefix (host-pinned at tests/ringbuffer.rs), matching
  the single C printk exactly.
- **Harness contract (check_rcu_window [2c])**: the family is
  MEASUREMENT-DERIVED ON BOTH SIDES (golden drop counts 2-3 and
  values 4.3M-16.9M disagree across the four goldens; totals
  31446.54/34505.41/38112.37/32165.96), so the lines are EXTRACTED
  from the byte-exact modeled window and HARD-checked structurally:
  exact shape regex per line, drop-family strictly between the node
  line and Brought-up, exactly one Total line strictly between
  Brought-up and Memory:, and EQUAL processor counts across the
  sides. The drop COUNT and all VALUES are permitted outcomes; a
  malformed/misplaced/missing family line fails loudly. The other
  three window checkers + compare_boot are unaffected (their
  windows do not reach the smp era).
- **Order witness**: golden timestamps show the drop lines with the
  APs' early local-clock stamps (0.027641 group) — the payload's AP
  records carry real sched_clock values; the [2c]/window contracts
  compare ts-STRIpped message bodies, so both families' AP-clock
  artifacts stay within the permitted timestamp class.

## 6. Verification plan

- apic crate: host tests pin the exact MMIO trace of
  `send_init_sequence` + `wakeup_secondary_cpu_via_init` (register
  order, values, ICR2-before-ICR, ×2 SIPI, ESR legs) against the §2
  pins; `cargo test --workspace` grows 1032 → 1032+N, 0 failures.
- fmt clean; clippy EXACTLY the 8 baseline payload sites.
- Spot boots (zero sentinels, reached-model): reg/flag ×
  {4096,2048,512,256}: the five window lines byte-identical to the
  F.20 baselines (timestamp-normalized identity diff EXCEPT the
  permitted classes + the new live-state evidence lines); the AP
  bring-up leaves NO console trace (C prints nothing for the AP
  legs on the golden path).
- check_rcu_window: 8 runs rc=0 (anchors unchanged; the [18]
  monotonic region ends before `smp: Bringing up` — AP-era
  timestamps were never in that contract).
- compare_boot DIFF-PASS (m4096 + defconfig): zero new/missing
  lines — the re-earn is byte-identical.
- matrix f21a: 8 boots × {reg,flag} × {256,512,2048,4096}, 20
  comparisons; record per-boot attempts.
- IN-PAYLOAD functional gates (silent on success): after the wait
  phase assert `f21_online == f16d3.cpu_present` (all four REAL),
  every `f21_callin[1..3] == 1` (the APs are LIVE — this is the
  functional witness: without a real SIPI-landed AP the boot
  SENTINELS, not a printed line), the online-derived `Brought up`
  count equals the topology count, the vector page reservation is
  still live, and the warm-reset BDA cells read back 0 (restored).
- Evidence dir `docs/evidence/f21-ap-bringup/f21a/` + upstream-map
  unit 78 + inventory 08 (B-33-2 → F.21a LANDED / F.21b OPEN).

## 7. Recorded deviations / risks

- AP joins the BSP's boot 4 GiB identity CR3 directly (C rebuilds
  `init_top_pgt` per AP through the trampoline mapping) — same
  observable address space on this fixture; noted.
- Shared boot GDT, no per-CPU GDT/TSS/IDT, interrupts stay disabled
  on the AP, `hlt` park after online (§4).
- Idle tasks / cpuhp states absent (§4) — the kick/wait phase model
  is the observable surface.
- The `f21_sync_req/source` substitution preserves the C rendezvous
  protocol and execution CPU (cpu0); the call-function queue itself
  is not modelled (§4).
- QEMU `wait_for_sipi` INIT-handler line: the v11.1.4 file for the
  target-side `CPU_INTERRUPT_INIT` handler was not located by path
  enumeration; the behaviour is pinned by the apic.c SIPI gate
  (second-SIPI ignored), the cpu.h SIPI seg-cache loader, and the
  golden's own boot on this QEMU (overmatch).
