# F.18b evidence — `init_sigframe_size` era (signal: max sigframe size)

Design: `docs/design/f18b-sigframe.md`. Unit id (maps):
`f18b-sigframe-size`. Image: `dist/f18b` record, sha256
`226c7ee5589ba03f1349919c95554494b4a3b86102126b50cc1d06fda67787e7`.

## What landed

The golden's `signal: max sigframe size: 1440` (m4096 L145,
between the F.18a Performance Events line and the SRCU pair) is now
produced by the REAL `init_sigframe_size` chain (signal.c:211-227,
early_initcall). The sizing arithmetic lives in the NEW
upstream-aligned no_std lib crate `rust/arch/x86/kernel/signal`
(package `x86-signal`): `max_sigframe_size` (signal.c:218-223 +
round_up), `fpu_get_fpstate_size` (fpu/signal.c:511-529),
`fpu_init_system_xstate_size_legacy` (fpu/init.c:180-199), and the
pinned layout constants `SIZEOF_SIGFRAME_IA32=732` (sigframe_ia32
field sum incl. `sigcontext_32` 88 + `_fpstate_32` 624),
`SIZEOF_FXREGS_STATE=512`, `SIZEOF_FREGS_STATE=112`,
`FRAME_ALIGNMENT=16`, `MAX_FRAME_PADDING=15`,
`MAX_XSAVE_PADDING=63`, `FP_XSTATE_MAGIC2_SIZE=4`;
CONFIG_IA32_EMULATION=y / CONFIG_X86_32=n mirror the reference
build's .config pending the Kconfig interface. The payload era
`f18b_init_sigframe_size` feeds the chain from the LIVE CPUID.1
legs FPU=EDX[0] (cpufeatures.h:21), FXSR=EDX[24] (:43), XSAVE=
**ECX[26]** (:131 — the correct bit; OSXSAVE is 27), records the
signal.c:207-208 statics in F18B_STATE (the future sigframe-
delivery era's inputs) and verifies them plus the 16-alignment
invariant in an endstate gate. Result: `round_up(732+15+(512+
112)+63, 16) = round_up(1434, 16) = 1440`, fixture-derived — the
value is never a hardcoded print.

## Honest absents (fail-loud sentinels, both unreachable on the
FXSAVE-without-XSAVE fixture — the golden shows only "x87 FPU
will use FXSAVE")

- no-FPU boot ⇒ the math-emu `sizeof(swregs_state)` sizing era:
  `f18b math-emu-swregs-sizing-era out of model`.
- XSAVE-live boot ⇒ `fpu__init_system_xstate()`/
  `init_xstate_size` CPUID.0xD sizing era (xstate.c:717-758):
  `f18b xstate-sizing-era out of model`.

## Measured results

- **spot4096/spot2048** (`f18b-spot4096.log`, `f18b-spot2048.log`):
  `signal: max sigframe size: 1440` present immediately after the
  F.18a line (golden position), zero FERRINUX-PANIC sentinels,
  shutdown sentinel reached.
- **reg4096** (`f18b-reg4096.log`): 300 → **301** normalized lines
  (+1 = the new era); `f18b-reg-compare.txt` compare_boot
  **DIFF-PASS**.
- `f18b-cmp-{4096,2048}-check_*.txt`: 8 window-checker runs rc=0
  with the extended rcu_window (44-line modeled sequence;
  `signal: max sigframe size: ` anchor added — unweakening).
- `clippy-f18b-final2.txt`: exactly the 8 baseline warning sites
  (interim passes 1-3 caught: missing `#![no_std]`, a dead-code
  statics warning fixed by the endstate gate, then
  `manual_is_multiple_of` with the u64-arg form).
- `cargo test --workspace`: **1032**/0, incl. the 4 new crate
  derivation tests (`fixture_path_is_golden_1440`,
  fpregs-only 928 variant, no-FPU out-of-model arm, round_up
  exact-multiple edge) — constants drift now fails on the host,
  not in a boot.
- During verification a THIRD wrong-bit artifact was found in
  mb32 (`feat_eibrs` from leaf-7 EDX[27]; C derives
  IBRS_ENHANCED from ARCH_CAP MSR bit 1 ∨ AUTOIBRS∧!SNP,
  common.c:1502-1506) — registered as an F.19 fidelity item
  (inventory 08), fixture-neutral.

## Matrix `f18ba` (`f18ba/`)

`MATRIX f18ba pass=20 fail=0 (of 20)` — 8 boots (reg/flag ×
{256,512,2048,4096}), all reached-model; 20 comparisons all PASS.
Attempts (PIT-flake policy): reg256=1 flag256=1 reg512=1
flag512=2 reg2048=1 flag2048=1 reg4096=1 flag4096=1. (A first
f18ba launch was killed at reg256 by a harness SIGTERM cascade on
its wait-shell — not a boot failure; the matrix was relaunched
clean, which is the ledger above.)
