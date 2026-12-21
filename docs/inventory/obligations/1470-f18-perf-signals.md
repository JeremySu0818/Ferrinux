- **F.18 — x86 perf events + signal-frame sizing** (arch/x86
  events + kernel/signal.c eras).
  - **F.18a LANDED 2026-12-20** (matrix f18aa **pass=20 fail=0**, attempts reg256=1 flag256=2 reg512=2 flag512=1 reg2048=1 flag2048=1 reg4096=1 flag4096=1, all boots reached-model;
    evidence `docs/evidence/f18a-perf-events/`; design
    `docs/design/f18a-perf-events.md`): golden L144
    `Performance Events: PMU not available due to virtualization,
    using software events only.` is now the output of the REAL
    detection chain — live vendor/family/PERFCTR_CORE/APIC bits,
    live amd_pmu template selection (legacy vs F15H + PERFMON_V2
    arms), the check_hw_exists config-loop bios bookkeeping and the
    genuine read/xor0xffff/write/readback probe trio EXECUTING real
    MSR ops (QEMU 11.1.4 TCG never traps these — source-verified
    default arms; the real 0xffff-vs-0 readback mismatch drives
    msr_fail, mirroring C's own emulator-detection comment), and
    the LIVE X86_FEATURE_HYPERVISOR bit = CPUID.1:ECX[31] selects
    the arm (cpufeatures.h word-4 table; QEMU sets 1:ECX[31] for
    every TCG model — target/i386/cpu.c:8486, the mechanism behind
    the golden's arm on bare TCG). out_bad_pmu zeroed-x86_pmu
    terminal state recorded. Empirical discovery during the unit:
    the interim EDX-leg boot printed C's faithful non-HV pair
    (`Failed to access perfctr msr (MSR c0010007 is 0)` — preserved
    in evidence) proving the trio's live side effects AND locating
    the wrong register; corrected the same unit.
    RECORDED UNMODELED (F.18a): (i) the probe-SUCCESS driver era
    (`%s PMU driver.` + perf_events_lapic_init + NMI handler +
    cpuhp + perf_pmu_register + the whole perf core/syscall stack)
    — sentinel-guarded `f18a-pmu-driver-success-era` (unreachable
    on TCG: readback always mismatches); (ii) intel_pmu_init /
    zhaoxin_pmu_init vendor arms — sentinel-guarded; (iii)
    hw_cache_event_ids table selection (internal, consumed by (i)).
  - FOLLOW-ON (OPEN): **F.16d-2 hv_bit fidelity correction** — the
    committed f16d2 model reads its HV gate bit from CPUID.1:EDX[31].
    (FOLLOW-ON AUDIT 2026-12-20, superseded text: the earlier claim
    "C never consults the bit" was WRONG — pinned C gates ALL THREE
    detectors on boot_cpu_has(X86_FEATURE_HYPERVISOR): vmware.c:
    464-483 (with the DMI else-if leg), mshyperv.c:336-338, kvm.c:
    915-924. The C bit is CPUID.1:ECX[31] (cpufeatures.h:136),
    always SET under QEMU TCG (cpu.c:8486), while EDX[31] is always
    CLEAR — so the model runs the wrong detector legs but lands the
    native verdict accidentally.)
    Behaviorally neutral on this fixture (TCG has no hypervisor
    leaves: signatures match no detector either way — both silent,
    matching the golden's bare-hardware boot), but a non-C register;
    correct by reading ECX[31] (keep the gates, keep nopv) in a
    small fidelity commit with the f16d2 matrix as the gate.
    **Merged into the F.19 fidelity-correction entry below.**
  - **F.18b LANDED 2026-12-20** (matrix f18ba ****pass=20 fail=0**, attempts reg256=1 flag256=1 reg512=1 flag512=2 reg2048=1 flag2048=1 reg4096=1 flag4096=1, all boots reached-model**;
    evidence `docs/evidence/f18b-sigframe/`; design
    `docs/design/f18b-sigframe.md`): golden L145
    `signal: max sigframe size: 1440` is now produced by the REAL
    init_sigframe_size chain (signal.c:211-227, early_initcall) —
    the sizing arithmetic lives in the NEW upstream-aligned lib
    crate `rust/arch/x86/kernel/signal` (init_sigframe_size +
    fpu__get_fpstate_size fpu/signal.c:511-529 + the legacy
    state-size decision fpu__init_system_xstate_size_legacy
    fpu/init.c:180-199), fed by the LIVE X86_FEATURE_FPU (1:EDX[0],
    cpufeatures.h:21) / FXSR (:43 EDX[24]) / XSAVE (:131 =
    1:ECX[**26**] — the correct bit) legs;
    round_up(732+15+(512+112)+63,16)=1440 re-derived by 4 host
    tests (tests/f18b_sigframe_derivation.rs) so no constants edit
    can silently drift the value (sigframe_ia32=732,
    _fpstate_32=624, fxregs_state=512, fregs_state=112 all carry
    pinned field-level derivations). The C statics
    max_frame_size/fpu_default_state_size (signal.c:207-208,
    consumed by the future sigframe-delivery era) are mirrored in
    F18B_STATE with an endstate gate; CONFIG_IA32_EMULATION/
    CONFIG_X86_32 are reference-config mirrors pending the Kconfig
    interface. RECORDED UNMODELED (fail-loud sentinels, both
    unreachable on the FXSAVE-without-XSAVE fixture): the no-FPU
    math-emu `sizeof(swregs_state)` sizing era; the XSAVE-live
    fpu__init_system_xstate()/init_xstate_size CPUID.0xD sizing
    era (xstate.c:717-758). check_rcu_window modeled window 43→44
    (signal anchor — unweakened).
