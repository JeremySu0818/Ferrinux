# F.18a evidence — Performance Events detection era

Design: `docs/design/f18a-perf-events.md`. Unit id (maps):
`f18a-perf-events`. Image: `dist/f18a` record, sha256
`5e277f38cf8c260238dc39d0c379b86687d4a044efc987e3360a0d19802ea22a`.

## What landed

`f18a_perf_events` (init_hw_perf_events mirror, core.c:2156-2303):
live vendor/family/PERFCTR_CORE/APIC/HV bits, live amd_pmu template
selection (legacy MSR_K7 vs F15H core-ext + PERFMON_V2 arms), C's
offset caches re-implemented, pmu_check_apic (live APIC + faithful
no-APIC pair), and the check_hw_exists mirror whose probe trio
executes REAL rdmsr/wrmsr/readback operations — the genuine
0xffff-vs-0 mismatch (QEMU 11.1.4 TCG ignores both legs:
`helper_rdmsr` default → 0, `helper_wrmsr` default → ignore, no
traps, source-verified) selects `msr_fail`, and the LIVE
`X86_FEATURE_HYPERVISOR` = CPUID.**1:ECX[31]** bit (cpufeatures.h
word-4 table; QEMU sets it for every TCG model — v11.1.4
target/i386/cpu.c:8486) selects the golden's virtualization arm.
out_bad_pmu zeroed-x86_pmu terminal state. `check_rcu_window.py`
modeled window 42→43 (anchor added — unweakening).

## The register-correction narrative (fail-loud in action)

`f18a-live-probe-edx-leg.log`: the interim boot (HV bit read from
EDX, wrong word) printed C's faithful NON-HV pair:
`Performance Events: Broken PMU hardware detected, ...` +
`Failed to access perfctr msr (MSR c0010007 is 0)` — simultaneously
PROOF that the probe really writes counter 3 and re-reads it
(readback 0 ≠ 0xffff) and the locator of the wrong register. After
the ECX fix (`f18a-spot4096.log`): the golden's line byte-exact.

## Measured results

- **spot4096/spot2048** (`f18a-spot4096.log`, `f18a-spot2048.log`):
  golden L144 line present immediately after `smpboot: CPU0:`;
  zero FERRINUX-PANIC sentinels; shutdown sentinel reached.
- **reg4096** (`f18a-reg4096.log`): 299 → **300** normalized lines
  (+1 = the new era); `f18a-reg-compare.txt` compare_boot
  **DIFF-PASS**.
- `f18a-cmp-{4096,2048}-check_*.txt`: 8 window-checker runs rc=0
  with the extended rcu_window (43-line modeled sequence).
- `clippy-f18a-pass*.txt`: final pass exactly the 8 baseline sites;
  interim pass1 caught one new dead-store warning (fixed).
- `cargo test --workspace`: 1028/0; `cargo fmt --check`: clean.

## Matrix `f18aa` (`f18aa/`)

`MATRIX f18aa pass=20 fail=0 (of 20)` — 8 boots (reg/flag ×
{256,512,2048,4096}), all reached-model; 20 comparisons all PASS.
Attempts (PIT-flake policy): reg256=1 flag256=2 reg512=2 flag512=1
reg2048=1 flag2048=1 reg4096=1 flag4096=1.
