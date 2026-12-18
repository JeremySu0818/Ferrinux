# M-B.32 evidence — the mitigations + FPU window (2026-12-18)

Golden lines **L126-L130** (byte-identical across all four goldens):

```
mitigations: Enabled attack vectors: user_kernel, user_user, SMT mitigations: auto
Spectre V2 : Mitigation: Retpolines
Spectre V1 : Mitigation: usercopy/swapgs barriers and __user pointer sanitization
Spectre V2 : Spectre v2 / SpectreRSB: Filling RSB on context switch and VMEXIT
x86/fpu: x87 FPU will use FXSAVE
```

The payload (`mb32_mitigations_fpu_window`) mirrors the
`cpu_select_mitigations` print choreography (arch/x86/kernel/cpu/
bugs.c:3281-3370) plus `fpu__init_system_xstate`
(arch/x86/kernel/fpu/xstate.c:808-823):

* **L126** `cpu_print_attack_vectors` (bugs.c:151-175, pr_fmt
  "mitigations: "): the four `cpu_attack_vector_mitigated` legs =
  `attack_vectors[]` (kernel/cpu.c:3193-3198 — USER_KERNEL +
  USER_USER true, GUEST_HOST/GUEST_GUEST = IS_ENABLED(CONFIG_KVM) =
  FALSE since CONFIG_KVM is NOT set in the pinned config; golden
  prints exactly two vectors) + `smt_mitigations = AUTO`
  (kernel/cpu.c:3234, no `mitigations=` cmdline).
* **L127** `cpu_set_bug_bits` (common.c:1466-1489): the AMD family-0xF
  whitelist row carries NO_MELTDOWN/NO_SSB/NO_L1TF/… but **no
  NO_SPECULATION / NO_SPECTRE_V2** → both bugs SET. The
  `spectre_v2_select_mitigation` AUTO leg: `should_mitigate_vuln` =
  USER_KERNEL||GUEST_HOST → FORCE body: runtime CPUID leaf 7 EDX
  bit 27 (X86_FEATURE_IBRS_ENHANCED, cpufeatures.h:223) CLEAR on the
  pinned TCG VM → `spectre_v2_select_retpoline()` =
  SPECTRE_V2_RETPOLINE (CONFIG_MITIGATION_RETPOLINE=y); printed by
  `spectre_v2_update_mitigation` under the SPECTRE_V2-bug gate.
* **L128** `spectre_v1_mitigation` static = AUTO
  (CONFIG_MITIGATION_SPECTRE_V1=y), `should_mitigate_vuln` TRUE →
  `spectre_v1_apply_mitigation` prints `spectre_v1_strings[AUTO]`.
* **L129** `spectre_v2_apply_mitigation` →
  `spectre_v2_select_rsb_mitigation(RETPOLINE)` (bugs.c:1989, the
  RETPOLINE case) prints the SpectreRSB RSB-filling line.
* **L130** `fpu__init_system_xstate`: FPU (CPUID 1 EDX.0) present,
  XSAVE (1 ECX.27) ABSENT on the pinned runtime leaf → the legacy
  branch prints `x87 FPU will use FXSAVE` (FXSR = 1 EDX.24 SET).

All feature inputs are READ AT RUNTIME via the M-B.30 `cpuid_leaf`
helper (leaf 0 vendor gate, leaf 1 signature + feature bits, leaf 7
EIBRS bit); the family-0xF whitelist key and the vendor gate fail
loud on VM drift (B-32-1, alongside the `mitigations=`/`spectre_v2=`/
`nospectre_v1` cmdline-token gates).

Boundary B-32-2 (documented): `X86_FEATURE_IBRS_ENHANCED` also merges
from `MSR_IA32_ARCH_CAPABILITIES` via the kernel's #GP-safe rdmsr
path; the payload has no exception-recovery infra yet (same domain as
the deferred L122-123 tsc pair and L139-140). The golden line itself
witnesses the ARCH_CAP contribution is zero (an EIBRS-capable CPU
would print the Enhanced/Automatic IBRS string); the boot
verification pass fails loud if the composed decision drifts.

Derivations: `docs/design/boot-mid-window-slice.md` §13. Checker:
`check_rcu_window.py` +5 anchors → **35-line modeled sequence**.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`cd7ce71f4458af325658f16ef68a63ea9cd52a8d2c98a4037aafed770b990cbb`,
record `build-record-mb32.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb32-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb32-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py (35-line sequence)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

Gates: workspace green (0 FAILED), kernel clippy at the 8-warning
baseline, x86_64-unknown-none check clean.
