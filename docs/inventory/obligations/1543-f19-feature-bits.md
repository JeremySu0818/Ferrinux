  - **F.19 LANDED 2026-12-20** (matrix f19a **pass=20 fail=0**, attempts reg256=1 flag256=1 reg512=1 flag512=2 reg2048=1 flag2048=1 reg4096=1 flag4096=1, all boots reached-model;
    evidence `docs/evidence/f19-feature-bit-fidelity/`; design
    `docs/design/f19-feature-bit-fidelity.md`) (formerly NEXT/OPEN
    — feature-bit fidelity corrections, merged
    with the F.16d-2 follow-on above): (1) f16d2 — the HV-bit GATE
    is faithful (pinned 7.3.9 C: vmware_platform gates on
    boot_cpu_has(X86_FEATURE_HYPERVISOR) with the DMI+port
    else-if leg, mshyperv.c ms_hyperv_platform returns 0 without
    it, __kvm_cpuid_base (kvm.c:915-924) gates on it — the older
    ledger claim "C never consults the bit" is CORRECTED by this
    audit). The real bug: the model reads the bit from
    CPUID.1:**EDX**[31]; the C bit is word 4 = CPUID.1:**ECX**[31]
    (cpufeatures.h:136), which QEMU SETS for every TCG model
    (cpu.c:8486) — so today's model takes the WRONG detector legs
    (DMI+port instead of the 0x4000xxxx signature legs), with the
    native verdict accidentally still right. Fix: read ECX[31].
    Golden witness: the reference kernel runs with ECX[31]=1 under
    this fixture yet prints bare-hardware (all detectors 0 —
    TCG has no hypervisor leaves), so the correction is
    log-invariant by construction. Faithful-shape fixes ride
    along: vmware's two priority values (0x40000000 sig leg vs 1
    DMI leg), the `hypercall mode` pr_info INSIDE the detector
    (before the priority merge / detection print, vmware.c:
    476-478) with vmware_select_hypercall's live ECX
    VMMCALL=BIT(0)|VMCALL=BIT(1) mask (vmware.h:70-71), and ms_-
    hyperv's FEATURES-leaf (0x40000004) HYPERCALL/VP_INDEX
    pr_warn legs INSIDE the detector with C's return-0-after-warn
    (mshyperv.c:343-357); (2) mb32 — XSAVE feature read uses
    1:ECX[**27**] (OSXSAVE) instead of the C bit 1:ECX[**26**]
    (cpufeatures.h:131-132); (3) mb32 — `feat_eibrs` is derived
    from leaf-7 EDX[27], but C derives X86_FEATURE_IBRS_ENHANCED
    from MSR IA32_ARCH_CAPABILITIES (0x10a) bit 1
    (ARCH_CAP_IBRS_ALL, msr-index.h:127/129) OR
    (X86_FEATURE_AUTOIBRS = CPUID.0x80000021:EAX[8], word-20
    table) && !X86_FEATURE_SEV_SNP, common.c:1502-1506 —
    implement the faithful live chain (rdmsr 0x10a + CPUID
    0x80000021 leg; SNP leg only when AUTOIBRS sets, else
    sentinel-honest; golden's Retpolines print proves the fixture
    lands false either way). The leaf-7 bit-27 comment in mb32
    mislabels word-7 bit 30 (auxiliary word) — word 7 is
    Linux-defined scattered flags, NOT leaf-7 output; no C
    register correspondence (audit evidence: this entry).
    Implementation verification: reg4096 normalized-identity vs
    the F.18b baseline = ONLY permitted drift (build stamp, `tsc:
    Detected` MHz + derived max_cycles/lpj/BogoMIPS, `Memory:`
    kernel-code 806K→807K live-size line); flag2048/flag4096
    zero non-drift; reg2048 adds one SeaBIOS
    `Booting from ROM...` preamble-concat artifact (host serial
    timing, payload-invariant); four boots zero sentinels all
    reached-model; compare_boot DIFF-PASS; 8 window-checkers
    rc=0; clippy 8-baseline; workspace 1032/0.
