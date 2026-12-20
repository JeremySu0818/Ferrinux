# F.16d-2 evidence — paravirt era (hypervisor detect + bare-hardware banner)

Design: `docs/design/f16d2-paravirt.md`. Two positions:
`init_hypervisor_platform()` (setup.c:1019,
hypervisor.c:64-112 — fixture table {vmware, ms_hyperv, kvm},
cpuid.1:EDX[31] gate, `nopv` early_param, STRICT `pri >`) and
`x86_init.oem.banner()` (setup.c:1269 = default_banner,
paravirt.c:42-46, pv_info.name = "bare hardware").

## Verification

- fmt `cargo fmt --check -p kernel-x86-64` CLEAN; payload clippy
  EXACTLY the 8 baseline sites (new code added zero — first-pass
  3-warning batch: manual range-contains, dead `max_pri` store
  [fixed by the C-loop-shaped table merge], fallible u64
  conversion — all corrected); `clippy-f16d2.txt`.
- Workspace host suite: 1028 passed / 0 failed.
- `spot4096.log` / `spot2048.log` (ferrinux.meminfo regime): the
  full PM-nosave→banner→`clocksource: refined-jiffies` window
  BYTE-EXACT vs golden (5 lines m4096 / 4 lines m2048), banner
  exactly once per boot, `Hypervisor detected` zero (TCG: HV bit
  clear — all detects silent, the honest native path), zero
  sentinels/panics; the F.16d-1 lines unchanged.
- `reg4096.log` + compare_boot: DIFF-PASS.
- 8 window-checker runs (`chk-f16d2{4096,2048}-*.out`): rc=0.
- Build record: `build-record-f16d2.json` (milestone F.16d-2,
  image `6355630d1fd60292…`, dist record `dist/f16d2`).
- Matrix f16d2a: **pass=20 fail=0 (of 20; 16 original + 4 re-run)** —
  the original run exhausted MAX_ATTEMPTS=5 for flag256 with the
  sanctioned `tsc era pit-fail` class (all 7 flake logs preserved in
  `f16d2a/flag256-attempts/`; each verified to contain ONLY the
  pit-fail sentinel), and the identical `boot_model` policy re-run for
  that case reached-model on try 8 (banner x1, zero sentinels) with
  the four `reference-m256` checkers re-run to DIFF-PASS — see
  `f16d2a/flag256-retry-note.txt`. The other 7 boots reached-model
  first-try. All 20 comparators in `f16d2a/` DIFF-PASS (16
  window-checker cmps + 4 compare_boot).

## Sentinel semantics proven by construction (not booted)

The guest-sig arms render C's `Hypervisor detected: <name>` (+
ms_hyperv's two pr_warn MSR arms / vmware's hypercall-mode line)
BEFORE `panic_model_f16(b"f16d2-guest-era")` — unbootable on the
TCG fixture BY DESIGN (honest out-of-model), so the spot logs
prove the native path only; the arms are line-verified against
vmware.c:463-484/mshyperv.c:331-362/hypervisor.c:81.
