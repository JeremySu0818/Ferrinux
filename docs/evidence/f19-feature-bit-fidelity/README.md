# F.19 evidence — feature-bit fidelity corrections

Design: `docs/design/f19-feature-bit-fidelity.md`. Unit id (maps):
`f19-feature-bit-fidelity`. Image: `dist/f19` record, sha256
`1d3460e655371921e033801bbd79d8f44289ee53d7f8cacb21c57383ae35327a`.

## What landed (three register-provenance corrections + shapes)

1. **f16d2 HV bit**: `hv_bit` now reads CPUID.1:**ECX**[31]
   (X86_FEATURE_HYPERVISOR, cpufeatures.h:136 word 4) — the model
   read EDX[31]. C gates all three detectors on the bit
   (vmware.c:465, mshyperv.c:336, kvm.c:920), and QEMU TCG SETS
   ECX[31] for every model (v11.1.4 cpu.c:8486, F.18a witness),
   so the corrected model now runs C's actual legs: the 0x4000xxxx
   signature probes (TCG publishes no hypervisor leaves ⇒ all 0 ⇒
   native — the golden booted with the bit set yet prints
   bare-hardware: witness-verified invariance). Shape fixes:
   detectors return C's PRIORITIES (vmware sig leg
   0x40000000/DMI leg **1**, ms_hyperv full pass 0x40000000);
   vmware's `vmware: hypercall mode: 0x%02x` pr_info moved INSIDE
   the sig-match leg (pr_fmt vmware.c:43) with the LIVE
   `vmware_select_hypercall` 0x40000010:ECX VMMCALL(BIT0)|
   VMCALL(BIT1) mask (:447-454, vmware.h:70-71) replacing the
   sentinel-path hardcoded 0x00; ms_hyperv's FEATURES-leaf
   (0x40000004) HYPERCALL/VP_INDEX pr_warn legs moved INSIDE the
   detector with C's return-0-after-warn (mshyperv.c:343-357);
   the DMI else-if leg gained the `dmi_available` conjunct
   (F16C_STATE flag, vmware.c:482).
2. **mb32 XSAVE**: feature bit 27→**26** (cpufeatures.h:131; 27 is
   OSXSAVE :132).
3. **mb32 eibrs**: the leaf-7-EDX[27] read (no C correspondence —
   word 7 is Linux's scattered-auxiliary table) replaced by C's
   derivation (common.c:1355-1362 + :1502-1506): ARCH_CAP gate =
   CPUID.7.0:EDX[29] (X86_FEATURE_ARCH_CAPABILITIES,
   cpufeatures.h:436,458) → conditional REAL rdmsr
   MSR_IA32_ARCH_CAPABILITIES 0x10a (msr-index.h:127) →
   ARCH_CAP_IBRS_ALL BIT(1) (:129) ∨ (X86_FEATURE_AUTOIBRS =
   CPUID.0x80000021:EAX[8], cpufeatures.h:479,487 — the leaf read
   LIVE — ∧ ¬SEV_SNP). The SNP conjunct leg is a fail-loud
   sentinel (`f19 sev-snp-guest-state era (AUTOIBRS leg) out of
   model`, provably unreachable: the golden's `Spectre V2 :
   Mitigation: Retpolines` print witnesses IBRS_ENHANCED false).

## Log-invariance measurements (the fidelity claim's gate)

Normalized diffs (timestamps stripped) F.18b-baseline vs F.19:

- `f19-reg4096-identity.diff` (vs f18b reg4096): ONLY build
  timestamp line, `tsc: Detected` MHz, tsc-early
  max_cycles/max_idle_ns, Calibrating-delay BogoMIPS/lpj, and
  `Memory: ... 806K→807K kernel code` (the payload really grew —
  a live-size line, permitted drift class).
- flag2048 / flag4096 (vs `f19a/../f18ba matrix logs`): 10 drift
  lines each, ZERO non-drift.
- reg2048: 11 drift lines + 1 SeaBIOS serial artifact
  (`Booting from ROM...` newline-concatenation vs the kernel
  banner — host-side timing, payload-invariant; the banner itself
  is present in both).
- Zero FERRINUX-PANIC sentinels in all four boots; all reached
  the shutdown sentinel.
- `f19-reg-compare.txt`: compare_boot **DIFF-PASS**;
  `f19-cmp-{4096,2048}-check_*.txt`: 8 window-checker runs rc=0
  (no checker changes — no log-line changes by construction).
- `clippy-f19-pass1.txt`: exactly the 8 baseline sites;
  `cargo fmt --check` clean; workspace **1032**/0 (no new tests —
  register provenance is guarded behaviorally by the era gates +
  the matrix).

## Matrix `f19a` (`f19a/`)

`MATRIX f19a pass=20 fail=0 (of 20)` — 8 boots (reg/flag ×
{256,512,2048,4096}), all reached-model; 20 comparisons all PASS.
Attempts (PIT-flake policy): reg256=1 flag256=1 reg512=1
flag512=2 reg2048=1 flag2048=1 reg4096=1 flag4096=1.
