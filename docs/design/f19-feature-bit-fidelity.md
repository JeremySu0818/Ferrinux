# F.19 — feature-bit fidelity corrections (f16d2 HV bit, mb32 XSAVE + eIBRS)

Status: DESIGN (implementation blocked only by the F.18b commit
sequence — main.rs freeze). Unit id (maps): `f19-feature-bit-fidelity`.
Inventory: docs/inventory/08 F.18 section, "NEXT (OPEN, F.19)" entry.

## Why (audit result, 2026-12-20)

Three committed models consult CPUID feature bits from the WRONG
register/bit. All three are behaviorally neutral on the pinned
fixture (the corrected legs provably land on the same verdicts), so
NO log line changes — this unit is pure fidelity: the model must
derive every value through the same register path the baseline
consults. Each defect was pinned with line-verified citations:

### D1 — f16d2 `hv_bit` read from CPUID.1:EDX[31] (wrong word)

- C: `X86_FEATURE_HYPERVISOR` = `( 4*32+31)` = CPUID.1:**ECX**[31]
  (cpufeatures.h:136; word 4 table header :105).
- All THREE fixture-table detectors consult it:
  vmware_platform vmware.c:463-487 (`if (boot_cpu_has(...))` :465,
  `else if (dmi_available && dmi_name_in_serial("VMware") &&
  __vmware_platform()) return 1;`), ms_hyperv_platform
  mshyperv.c:331-362 (`if (!boot_cpu_has(...)) return 0;` :336-338),
  `__kvm_cpuid_base` kvm.c:915-924 (`if (boot_cpu_has(...))
  return cpuid_base_hypervisor(KVM_SIGNATURE, 0);` :920-922).
- Correction to the OLDER ledger claim ("C never consults the
  bit", f18a-era): WRONG — superseded in inventory 08. The gate is
  faithful; the REGISTER is the bug.
- Model today (main.rs :10368-10369): `edx1 & (1 << 31)` — EDX[31]
  is always 0 under QEMU TCG, while the C bit ECX[31] is always
  SET for every TCG model (QEMU v11.1.4 target/i386/cpu.c:8486;
  empirically proven by golden L144, the F.18a virtualization
  arm). Consequence today: the model runs the DMI+port else-if
  leg instead of C's 0x4000xxxx signature legs — right verdict
  (native) for the wrong reason.
- Shape fixes riding along (faithful-shape of the same functions):
  - `vmware_platform` returns TWO distinct priorities: the sig leg
    returns `CPUID_VMWARE_INFO_LEAF` (0x40000000), the DMI leg
    returns 1 (vmware.c:479/:482) — the model collapses both to a
    bool→0x40000000 at the call site. Fix: detectors return pri.
  - the `hypercall mode: 0x%02x` pr_info runs INSIDE the sig-match
    leg (vmware.c:476-477), i.e. BEFORE the priority merge and
    before any `Hypervisor detected:` print; mode comes from
    `vmware_select_hypercall` = cpuid(0x40000010).ecx &
    (VMMCALL BIT(0)|VMCALL BIT(1)) (vmware.c:447-454,
    vmware.h:70-71) when eax >= 0x40000010, else the 0 default —
    still printed. The model renders a hardcoded `0x00` AFTER the
    detection print on the winner path. Fix: move into the
    detector with the live ECX mask; drop the call-site block.
  - the C `dmi_available` conjunct (vmware.c:481) is modeled from
    F16C_STATE.dmi_available (field exists, :9311).
  - `ms_hyperv_platform`'s FEATURES-leaf legs run INSIDE the
    detector and return 0 (undetected) AFTER the pr_warns
    (mshyperv.c:343-357: `HYPERV_CPUID_FEATURES`=0x40000004 EAX
    bit 5/6, HV_MSR_HYPERCALL_AVAILABLE/HV_MSR_VP_INDEX_AVAILABLE)
    — the model prints both warns on the winner path AFTER the
    detection print and treats sig-match as unconditional
    detection. Fix: move into the detector with C's
    return-0-after-warn.
  - `__kvm_cpuid_base` also has `boot_cpu_data.cpuid_level < 0`
    (:917) — never true here (cpuid is used throughout); no model
    change (documented).
- Fixture-invariance argument (why logs stay byte-identical):
  the golden kernel runs with ECX[31]=**1** under this fixture and
  still prints `Booting paravirtualized kernel on bare hardware`
  (golden L82 m4096) with NO `Hypervisor detected:` line — the
  real detectors probed the 0x4000xxxx legs (QEMU TCG publishes NO
  hypervisor CPUID leaves) and found nothing. The corrected model
  takes exactly that path; the `f16d2-guest-era` sentinel becomes
  unreachable for the same witness-verified reason it is
  unreachable today.

### D2 — mb32 XSAVE read from 1:ECX[27] (OSXSAVE) instead of [26]

- C: X86_FEATURE_XSAVE = `( 4*32+26)` (cpufeatures.h:131);
  OSXSAVE = `+27` (:132). Model (main.rs :12855): `(ecx1 >> 27)`.
- Used at :12950 (`feat_xsave` out-of-model guard) and in the
  fpu-init selection chain of the M-B.32 window. QEMU TCG: both
  bits 0 (XSAVE-less fixture — the golden's FXSAVE-only FPU lines
  are the witness) ⇒ verdict-identical. Fix: `>> 26` + comment.

### D3 — mb32 `feat_eibrs` derived from leaf-7 EDX[27] (no C
correspondence)

- The comment "word 7 bit 30 (cpufeatures.h:223)" mislabels
  X86_FEATURE_IBRS_ENHANCED `( 7*32+30)`: word 7 is the
  LINUX-DEFINED auxiliary table (cpufeatures.h:189-190), not a
  register output. No C code reads leaf-7 EDX bit 27 for it.
- C truth (common.c `cpu_set_bug_bits`):
  `x86_arch_cap_msr = x86_read_arch_cap_msr()` (:1468, the
  accessor :1355-1362 gates `rdmsrq(MSR_IA32_ARCH_CAPABILITIES)`
  on X86_FEATURE_ARCH_CAPABILITIES = `(18*32+29)` =
  CPUID.7.0:EDX[29], cpufeatures.h:458 + word-18 header :436;
  MSR 0x10a msr-index.h:127); then
  `if ((x86_arch_cap_msr & ARCH_CAP_IBRS_ALL /*BIT(1)*/,
  msr-index.h:129) || (cpu_has(X86_FEATURE_AUTOIBRS) &&
  !cpu_feature_enabled(X86_FEATURE_SEV_SNP)))
  setup_force_cpu_cap(X86_FEATURE_IBRS_ENHANCED)`
  (common.c:1502-1506). X86_FEATURE_AUTOIBRS = `(20*32+ 8)` =
  CPUID.0x80000021:EAX[8] (cpufeatures.h:479-487);
  X86_FEATURE_SEV_SNP = `(19*32+ 4)` (:467).
- Faithful replacement: ARCH_CAPABILITIES CPUID gate → conditional
  REAL rdmsr 0x10a → IBRS_ALL test; else the live
  CPUID.80000021:EAX[8] leg; the `!SEV_SNP` conjunct is only
  consulted when AUTOIBRS SETS — SNP guest-state detection is an
  unimplemented era ⇒ fail-loud there (honest, provably
  unreachable: the golden's `Spectre V2 : Mitigation:
  Retpolines` print proves IBRS_ENHANCED false on this fixture,
  and TCG reports neither ARCH_CAPABILITIES nor AUTOIBRS).
- The :12950 guard (`|| feat_eibrs` → sentinel) keeps its meaning.

## Implementation spec (main.rs)

1. f16d2 era (`:10206-10449`):
   - header comment: correct the "QEMU TCG default: ... EDX bit 31
     CLEAR" rationale → ECX[31] SET by TCG; native verdict comes
     from signature misses; golden bare-hardware line = witness.
   - `f16d2_init_hypervisor_platform`: `hv_bit` from `cpuid_leaf(1)`
     ECX (third tuple element).
   - `f16d2_vmware_detect(hv_bit) -> u32`: C-shape per D1 (pri
     0x40000000 sig leg with the in-detector mode print over the
     LIVE 0x40000010:ECX mask; else-if dmi_available &&
     dmi_serial_has && port_probe ⇒ pri 1; else 0).
   - `f16d2_ms_hyperv_detect(hv_bit) -> u32`: C-shape per D1
     (gate, range, sig, FEATURES warns + return-0; pri
     0x40000000 = HYPERV_CPUID_VENDOR_AND_MAX_FUNCTIONS on full
     pass).
   - `f16d2_kvm_detect(hv_bit) -> u32`: unchanged legs, gate now
     fed by the corrected bit.
   - call site: `found` merge over `[pri,name]` triples unchanged
     (strict `pri >`); DELETE the ty==1 mode block and the ty==2
     warn block from the sentinel path (they moved into the
     detectors); keep `Hypervisor detected:` print + hyper-state
     + `f16d2-guest-era` sentinel + endstate gate.
2. mb32 era (`:12852-12857`): XSAVE `>> 26`; replace `feat_eibrs`
   derivation with the D3 chain (new sentinel string
   `sev-snp-guest-era` via the era's existing
   `panic_model_mitigations_fpu`-style fail-loud, or a dedicated
   one; comment cites common.c:1502-1506).
3. NO other site changes; no new crates; checker untouched (no
   log-line changes ⇒ windows unchanged).

## Verification plan

- Static: fmt, clippy exactly the 8 baseline sites, workspace
  tests (expect 1032/0 — no new tests required; the correction is
  register provenance, guarded behaviorally by the boot gates).
- Boot pair (BEFORE vs AFTER): reg4096 + flag4096 + reg2048 +
  flag2048 logs must be BYTE-IDENTICAL (modulo timestamps/TSC
  lines — normalized diff empty) to the F.18b baseline logs;
  zero sentinels; `Hypervisor detected`/`hypercall mode`/
  `x86/hyperv`/`Spectre V2` census identical (all 0 except the
  Retpolines line).
- compare_boot DIFF-PASS + the 8 window-checker runs rc=0.
- Matrix `f19a` (8 boots × 10 checks = pass=20 fail=0) as the
  mandated gate for payload-touching changes.
- Endstate: F16D2_X86_HYPER remains NATIVE (existing gate); mb32
  guards intact.

## Honest absences (unchanged, re-declared)

- Xen PV/HVM, Jailhouse, ACRN, BHYVE detector entries: config-dead
  in the reference .config (f16d2 pinned).
- Guest platform eras (init_platform, pv patching, guest_late_-
  init): sentinel `f16d2-guest-era` (provably unreachable here).
- SEV-SNP guest-state detection: sentinel on the AUTOIBRS leg
  (provably unreachable; golden Retpolines witness).
- The ebx==MAGIC echo of `__vmware_platform` (documented
  port-protocol seam, unchanged).
