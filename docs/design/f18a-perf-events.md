# F.18a — Performance Events detection era (`init_hw_perf_events`)

Status: IMPLEMENTED (matrix f18aa verifying; post-F.17b first
functional unit of the tail roadmap `/tmp/opencode/f17b-missing.txt`;
first missing golden line L144 `@0.461528`).

## Golden target

m4096 golden L144 (between `smpboot: CPU0:` L143 and `signal: max
sigframe size:` L145 — the latter is NOT yet emitted; it is the next
unit F.18b, so F.18a inserts between CPU0 and the SRCU window that
today follows CPU0 directly):

```
Performance Events: PMU not available due to virtualization, using software events only.
```

Current payload gap (f17b reg4096 audit): the boot jumps
`smpboot: CPU0:` → `rcu: Hierarchical SRCU implementation.`; this era
+ the sigframe era + the calibrate-delay trio + `smpboot: Total of 4
processors activated` are the missing cluster in that neighborhood.

## Pinned C chain (upstream 7.3.9 @ d88db0afb, line-verified)

Producer `init_hw_perf_events`, `arch/x86/events/core.c:2156`,
`early_initcall` (:2303). Golden-position note: both neighbors
(`init_sigframe_size`, signal.c:211-227) are ALSO `early_initcall`s
printing at 0.46x BEFORE `smp: Bringing up secondary CPUs` — the
golden reference boot (the spec) orders this era between the CPU0
announce and the sigframe announce; the payload model chain mirrors
golden order exactly as every prior era does.

Flow (fixture: vendor AMD, family 0xf):

1. `pr_info("Performance Events: ")` (core.c:2161) — line prefix,
   every arm continues via `pr_cont`.
2. Vendor switch (:2163-2180): AMD → `amd_pmu_init()`
   (amd/core.c:1529):
   - `boot_cpu_data.x86 < 6` → `-ENODEV` (:1534-1535). Live family
     (leaf 0x8000_0001 EAX bits 8-11 + extended).
   - `x86_pmu = amd_pmu` template (:1321-1335): name "AMD",
     eventsel `MSR_K7_EVNTSEL0` 0xc001_0000, perfctr
     `MSR_K7_PERFCTR0` 0xc001_0004, `cntr_mask64 =
     GENMASK(AMD64_NUM_COUNTERS-1)=0xF` (4 counters),
     addr_offset = `amd_pmu_addr_offset` (core.c amd/core.c:319-345:
     legacy offset=index; PERFCTR_CORE offset=index<<1; cached in
     `event_offsets[]`/`count_offsets[]`).
   - `amd_core_pmu_init()` (amd/core.c ~:1425):
     `!boot_cpu_has(X86_FEATURE_PERFCTR_CORE)` (CPUID.0x8000_0001
     ECX[23], cpufeatures.h:181 `6*32+23`) → `return 0` keeping the
     LEGACY template. Set → eventsel/perfctr = `MSR_F15H_PERF_CTL`
     0xc001_0200 / `MSR_F15H_PERF_CTR` 0xc001_0201, `cntr_mask64 =
     GENMASK(AMD64_NUM_COUNTERS_CORE-1)` (6), and PERFMON_V2
     (CPUID.0x8000_0022 EBX bit 3) sub-arm → version 2 +
     `num_core_pmc` = EBX[7:0] counter mask.
   - `num_possible_cpus()==1` → amd_nb_constraints=0 (internal; our
     fixture possible=4). `x86 >= 0x17` → cache-event table select
     (internal; fixture fam 15 → legacy table).
   - any nonzero err → `pr_cont("no PMU driver, software events
     only.\n")` + `goto out_bad_pmu` (core.c:2180-2185).
3. `pmu_check_apic()` (core.c:1886-1902): `boot_cpu_has
   (X86_FEATURE_APIC)` → silent return (fixture: APIC live-set; the
   no-APIC double-`pr_info` OUT OF MODEL — sentinel).
4. `check_hw_exists(cntr_mask, fixed_cntr_mask)` (core.c:268-354):
   - initial locals pinned: `val_fail=-1, val_new=~0, reg_fail=-1,
     reg_safe=-1, bios_fail=0`.
   - `for_each_set_bit i ∈ cntr_mask`: `reg =
     x86_pmu_config_addr(i)` (perf_event.h:1219: eventsel +
     addr_offset(i,true)); `rdmsrq_safe(reg)` fail → `goto msr_fail`;
     `val & ARCH_PERFMON_EVENTSEL_ENABLE` (1<<22) → `bios_fail`
     bookkeeping (val_fail/reg_fail); else `reg_safe = i`.
   - `*(u64*)fixed_cntr_mask` — AMD template leaves it EMPTY → fixed
     block (MSR_ARCH_PERFMON_FIXED_CTR_CTRL 0x38d) skipped.
   - `reg_safe == -1` → `reg = -1; goto msr_fail` (all-enabled).
   - emulator probe (:317-331): `reg = x86_pmu_event_addr(reg_safe)`
     (perfctr + addr_offset(i,false)); rd → fail→msr_fail; `val ^=
     0xffff`; `wrmsrq_safe(reg,val)`; rd again into val_new;
     `ret || val != val_new` → msr_fail.
   - success + bios_fail → `pr_cont("Broken BIOS detected, complain
     to your vendor.\n")`-pair then return true →
     `pr_cont("%s PMU driver.\n", x86_pmu.name)` full-driver era.
   - `msr_fail:` (:344-352): `boot_cpu_has(X86_FEATURE_HYPERVISOR)`
     (CPUID.1:EDX[31], cpufeatures.h:136) →
     `pr_cont("PMU not available due to virtualization, using
     software events only.\n")` — **the golden arm**; else
     `pr_cont("Broken PMU hardware detected, using software events
     only.\n")` + `pr_err("Failed to access perfctr msr (MSR %x is
     %Lx)\n", reg, val_new)` (:348-350). return false → caller
     `goto out_bad_pmu`.
5. `out_bad_pmu:` (:2299-2302): `x86_pmu_free_hybrid();
   memset(&x86_pmu, 0, sizeof); return err(0)` — the functional
   terminal state is a ZEROED x86_pmu (no PMU registered: the NMI
   handler, cpuhp states and `perf_pmu_register` of the success path
   are NOT reached).

## Fixture probe semantics (QEMU 11.1.4 TCG — source-verified)

Fetched v11.1.4 `target/i386/tcg/system/misc_helper.c` (GitHub API,
`helper_rdmsr` :330 / `helper_wrmsr` :133):

- `rdmsr` default arm: `/* XXX: exception? */ val = 0;` — unknown
  MSR READ silently returns 0 (no #GP). 0xc001_0000-7 and
  0xc001_0200+ hit default (no AMD-PMC case in the switch).
- `wrmsr` default arm: `/* XXX: exception? */ break;` — unknown MSR
  WRITE silently IGNORED (no #GP; `error:`/raise only for the named
  error paths).

⇒ the probe NEVER traps on this fixture: all rdmsr/wrmsr "succeed",
readback is 0, `val(0xffff) != val_new(0)` → `msr_fail` — precisely
the qemu/kvm "don't trap and always return 0s" emulator case the C
comment (:313-316) describes, and the mechanism by which the REFERENCE
kernel took the golden's virtualization arm. **No #GP-fixup
machinery is needed**; the payload's probe is a plain
`rdmsr_leg`/`f16b_wrmsr`/`rdmsr_leg` sequence performing the REAL
C operations, and the genuine readback mismatch drives the branch.
The write is executed (faithful side effect; ignored by TCG), the
readback is re-read, the comparison is a real comparison.

`X86_FEATURE_HYPERVISOR` read LIVE. **REGISTER CORRECTION made
empirically during implementation**: the capability word table shows
word 4 = **CPUID.1:ECX** (cpufeatures.h:105), so
`X86_FEATURE_HYPERVISOR = 4*32+31` is bit **ECX[31]**, NOT EDX[31]
(my first reading, corrected after a first live boot took the
non-HV arm and printed `Failed to access perfctr msr (MSR c0010007
is 0)` — itself the proof that the probe trio executes the real
operations: counter 3's read-back 0 vs the 0xffff write). QEMU sets
the bit for EVERY model under TCG (v11.1.4 target/i386/cpu.c:8486
`env->features[FEAT_1_ECX] |= CPUID_EXT_HYPERVISOR`) — the
mechanism behind the golden's virtualization arm on a bare TCG
boot. `X86_FEATURE_PERFCTR_CORE` (word 6 = 0x80000001:ECX[23]) and
APIC (word 0 = 1:EDX[9]) verified against the same table;
PERFMON_V2 = leaf 0x8000_0022 **EAX bit 0** (scattered.c:69),
num_core_pmc = **EBX[3:0]** (cpuid_0x80000022_ebx bitfield,
perf_event.h:287-297). The F.16d-2 model's `hv_bit` gate reads the
EDX leg (always 0 under QEMU) — behaviorally neutral on this
fixture (C's detectors check only the 0x4000xxxx signatures, never
the bit — hypervisor.c:63-83) but a modeling artifact registered as
a fidelity follow-up (inventory 08).

## Payload design

New era module (kept with the perf subsystem, NOT the entry
orchestration, per source-tree rule — but the payload crate is single
main.rs today like all eras): `f18a_perf_events(zp)` called between
the smpboot-CPU0 era and the SRCU window.

- `PERF_STATE`: `x86_pmu`-shaped record: name (vendor string),
  eventsel/perfctr bases, `cntr_mask64`, `version`,
  `fixed_cntr_mask` (0), `addr_offset` cache tables (16-entry
  `event_offsets`/`count_offsets` mirrors, `X86_PMC_IDX_MAX`-shaped
  32-entry), terminal `disabled` (zeroed template) flag, probe
  outcome + last `reg`/`val_new` (the pr_err leg).
- Vendor switch arms: AMD/HYGON (HYGON = amd flow, name "HYGON")
  implemented; INTEL/ZHAOXIN/CENTAUR live-vendor → explicit
  out-of-model sentinel (`FERRINUX-PANIC-MODEL: perf vendor PMU init
  out of model`) — vendor is AuthenticAMD on this fixture (already
  live-verified by the F.16b/M-B.30 sentinels), so the sentinel is
  fail-loud for cross-vendor drift, never wrong output.
- `check_hw_exists` modeled with faithful loop bounds/arms
  (`for_each_set_bit` over live mask, ENABLE-bit bios tracking incl.
  val_fail/reg_fail state, reg_safe -1 arm, probe trio).
- msr_fail arms live-selected by the HV bit (both arms' exact bytes;
  the non-HV pr_err prints `%x` reg / `%Lx` val_new per C).
- Probe-SUCCESS path (real hardware / PMC-writable emulator): the
  downstream ("AMD PMU driver." announce + `attr_rdpmc`, quirks,
  `perf_events_lapic_init`, NMI handler, cpuhp states,
  `perf_pmu_register`) is NOT implemented ⇒ fail-loud sentinel
  BEFORE any success bytes are emitted (never a success message we
  cannot back), with the honest-absent obligation recorded in
  inventory 08. On TCG this arm is unreachable (readback always 0).
- Terminal state (all fail arms): PERF_STATE zeroed template +
  `pmu_registered=false` — the state downstream perf-core consumers
  will legitimately observe (matches C's memset).
- Sentinel placement discipline: sentinels wrap the genuinely
  implemented era for inputs beyond implemented coverage (vendor,
  success probe, no-APIC) — not scaffolds; era output only from live
  state/operations.

## Verification plan

- fmt clean; clippy exactly the 8 baseline sites; workspace 1028/0.
- Spot boots 4096/2048: golden L144 window bytes
  `Performance Events: PMU not available due to virtualization,
  using software events only.` present immediately after the CPU0
  line; zero FERRINUX-PANIC sentinels.
- Window regression: L143-L148 span byte-exact vs golden (normalized
  timestamps); all four existing checkers × {flag4096/m4096,
  flag2048/defconfig} rc=0; reg4096 compare_boot DIFF-PASS.
- CHECKER EXTENSION (unweakening): `check_rcu_window.py` [1] compares
  the replacement window to the anchor-assembled modeled sequence
  EXACTLY (length + bytes), so the anchor list gains
  `(b"Performance Events: ", 1)` between `(b"smpboot: CPU0: ", 1)`
  and `(b"rcu: Hierarchical SRCU", 2)` — the modeled sequence GROWS
  (same byte-exact policy). The neighboring golden `signal:` line
  stays unanchored until F.18b implements it (replacement must NOT
  emit it yet — same as today's skipped lines).
- reg-vs-flag log parity preserved.
- Full matrix `f18aa` (8 boots / 20 checks) on the recorded image.
- Live-input evidence: FIRST-boot data (`docs/evidence/f18a-perf-events/`):
  the interim EDX-leg boot printed C's faithful non-HV pair with
  `MSR c0010007 is 0` — direct proof the probe trio really
  reads/writes/re-reads counter 3 (0 != 0xffff → genuine
  `msr_fail`), and the empirical discovery of the ECX[31] bit
  position (design text above). The final boot's
  virtualization-arm selection is therefore data-driven (live
  ECX[31] set + live mismatch), never pinned.

## Ledger obligations registered with this unit

- x86 PMU driver SUCCESS era (full amd/intel driver + perf core
  registration) — honest absent, sentinel-guarded.
- Intel/Hygon-alias/Zhaoxin/Centaur vendor init eras — honest
  absent, sentinel-guarded.
- (next unit F.18b) `signal: max sigframe size` — FULLY DERIVED
  (pinned structs): MAX_FRAME_SIGINFO_UCTXT_SIZE =
  `sizeof(sigframe_ia32)` (CONFIG_IA32_EMULATION=y in the reference
  config) = 4+4+88(sigcontext_32)+624(_fpstate_32: 28+80(_st[8]
  x10-byte _fpreg)+4+24+8+128+128+176+48)+4+8 = **732**
  (sigframe.h/sigcontext.h uapi); `fpu__get_fpstate_size` =
  fpu_user_cfg.max_size = `sizeof(fxregs_state)` = **512**
  (FXSR-on/XSAVE-off legacy path, fpu/init.c:186-199 — fixture has
  no XSAVE per the golden's bare "x87 FPU will use FXSAVE") + 0
  (!use_xsave → no FP_XSTATE_MAGIC2_SIZE) + `sizeof(fregs_state)` =
  **112** (28+80+4, fpu/types.h; IA32_EMULATION&&FXSR arm,
  fpu/signal.c:511-529). max_frame = round_up(732+15+624+63, 16) =
  round_up(1434,16) = **1440 = the golden value**, all terms either
  LIVE feature bits (FPU/FXSR/XSAVE) or config-compile layout
  constants — a clean functional era.
