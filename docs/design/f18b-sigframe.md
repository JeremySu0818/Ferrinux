# F.18b — `init_sigframe_size` era (`signal: max sigframe size: 1440`)

Status: DESIGN (next unit after F.18a; golden L145 `@0.4625` —
between the F.18a `Performance Events:` line and the SRCU pair).

## Golden target (both goldens, byte-identical content)

```
signal: max sigframe size: 1440
```

## Pinned C chain (upstream 7.3.9 @ d88db0afb, line-verified)

`init_sigframe_size`, `arch/x86/kernel/signal.c:211-227`,
`early_initcall` (:227). Sequence (:214-224):

1. `fpu_default_state_size = fpu__get_fpstate_size()`
   (`arch/x86/kernel/fpu/signal.c:511-529`):
   `ret = fpu_user_cfg.max_size;`
   `if (use_xsave()) ret += FP_XSTATE_MAGIC2_SIZE;`
   (`= sizeof(FP_XSTATE_MAGIC2)` = 4, uapi sigcontext.h:23)
   `if ((IS_ENABLED(CONFIG_IA32_EMULATION) || IS_ENABLED
   (CONFIG_X86_32)) && use_fxsr()) ret += sizeof(struct
   fregs_state);`
2. `max_frame_size = MAX_FRAME_SIGINFO_UCTXT_SIZE +
   MAX_FRAME_PADDING` — with `CONFIG_IA32_EMULATION=y` (reference
   build `.config`: `CONFIG_IA32_EMULATION=y` ✓) the worst-case arm
   is `sizeof(struct sigframe_ia32)` (:182; `FRAME_ALIGNMENT=16`
   :86, `MAX_FRAME_PADDING=15` :88).
3. `max_frame_size += fpu_default_state_size + MAX_XSAVE_PADDING`
   (63, :192).
4. `round_up(max_frame_size, FRAME_ALIGNMENT)`.
5. `pr_info("max sigframe size: %lu\n", max_frame_size)` —
   `pr_fmt(fmt) KBUILD_MODNAME ": " fmt` → prefix
   `"signal: "` (:225).

`fpu_user_cfg.max_size` (fixture: XSAVE-less → the LEGACY config,
`fpu__init_system_xstate_size_legacy`, fpu/init.c:180-199):
`!FPU -> sizeof(swregs_state)`; `FXSR -> sizeof(fxregs_state)`;
else `sizeof(fregs_state)`. (XSAVE CPUs: `init_xstate_size` =
CPUID.(0xD,0):EBX — the xstate-sizing era, sentinel here; the
golden proves this fixture XSAVE-less: the boot carries NO
`Supporting XSAVE feature` lines, and M-B.32 already renders the
golden's `x87 FPU will use FXSAVE`.)

## The derivation (all terms pinned from source — matches the golden)

- `sizeof(sigframe_ia32)` (asm/sigframe.h + uapi sigcontext.h):
  `pretcode` 4 + `sig` 4 + `sigcontext_32` 88 (8×u16 + 11×u32 +
  cs/flags/sp_at_signal/ss pairs 16 + fpstate/oldmask/cr2 12) +
  `_fpstate_32` 624 (7×4 + `_st[8]`×10 (`_fpreg` 10B) = 80 +
  status+magic 4 + `_fxsr_env[6]` 24 + mxcsr+reserved 8 +
  `_fxsr_st[8]`×16 + `_xmm[8]`×16 + padding1 176 + padding2/
  sw_reserved 48) + `extramask[1]` 4 + `retcode[8]` 8 = **732**.
- legacy `max_size` = `sizeof(fxregs_state)` = **512** (FXSR arm;
  fixture FXSR ✓ live).
- `use_xsave()` FALSE on the fixture → **+0**.
- IA32_EMULATION && `use_fxsr()` → `+ sizeof(fregs_state)` = **112**
  (7×u32 + `st_space[20]` + status, fpu/types.h — no trailing
  padding in 7.3.9).
- `round_up(732 + 15 + (512 + 112) + 63, 16) = round_up(1434, 16)`
  = **1440 = the golden value** ✓.

## Payload design

`f18b_init_sigframe_size()` called between `f18a_perf_events()` and
`mb25_srcu_announce()`:

- LIVE bits: FPU = 1:EDX[0] (cpufeatures.h:21 word 0), FXSR =
  1:EDX[24] (:43), XSAVE = 1:ECX[26] (:131 — **bit 26**; note the
  registered fidelity follow-ups re the wrong-bit artifacts in
  f16d2/mb32, inventory 08).
- Live branch selects the legacy `max_size` (512/112 arms
  implemented; **FPU-absent** arm → `swregs_state` sizing belongs to
  the math-emu era → fail-loud sentinel). **XSAVE-live** arm →
  `init_xstate_size`/CPUID.0xD sizing era UNIMPLEMENTED → fail-loud
  sentinel (`f18b-xstate-sizing-era`, honest-absent; unreachable on
  the fixture — the golden proves XSAVE-off).
- CONFIG constants mirrored from the reference `.config`
  (IA32_EMULATION=y arm; 64-bit config: X86_32=n): the 732/63/15/
  112 layout constants documented at their pinned definitions (the
  same compile-layout modeling used across M-B.32/M-B.14 sizing).
- Print: `signal: max sigframe size: ` + `%lu` (co.dec_width
  minimal) — value COMPUTED from the live arms + layout constants,
  never pinned (a future XSAVE-capable fixture fails loud at the
  xstate sentinel rather than misprinting).
- Checker (unweakening): `check_rcu_window.py` anchor
  `(b"signal: max sigframe size: ", 1)` inserted between
  `Performance Events:` and `rcu: Hierarchical SRCU`; modeled
  window 43 → 44; docstring deferred list loses L140.

## Verification plan

- fmt/clippy 8-baseline/workspace 1028; spot 4096/2048 (line
  present at position, zero sentinels); reg4096 300→301 lines +
  compare_boot DIFF-PASS; 8 checker runs rc=0; reg-vs-flag parity;
  matrix `f18ba` (8 boots / 20 checks).
- Host-side derivation test (workspace `cargo test`): the layout
  arithmetic above re-implemented in the host test crate and
  asserted == 1440 with the SAME constant sources (guards a future
  constants edit from silently drifting).
- Ledger: F.18b → LANDED; `xstate sizing era` + `math-emu swregs
  sizing` registered honest-absent.
