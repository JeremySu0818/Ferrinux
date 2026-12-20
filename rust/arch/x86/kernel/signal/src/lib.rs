//! F.18b: the x86 signal-core sizing subset — `init_sigframe_size`
//! (arch/x86/kernel/signal.c:211-227, `early_initcall` :227) with
//! the `fpu__get_fpstate_size()` (arch/x86/kernel/fpu/signal.c:
//! 511-529) and legacy-state-size (arch/x86/kernel/fpu/init.c:
//! 180-199) legs. Design: docs/design/f18b-sigframe.md.
//!
//! Pure sizing math: the CPU feature bits, the sentinel branches
//! and the print live in the payload era caller (the CPUID legs are
//! the arch caller's); this crate mirrors the C arithmetic and the
//! pinned layout constants. CONFIG constants mirror the REFERENCE
//! build configuration (`CONFIG_IA32_EMULATION=y` in
//! `/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/
//! .config`; 64-bit config → `CONFIG_X86_32=n`); a Kconfig-driven
//! build will feed them once the Kconfig interface lands.
//!
//! All constants carry their pinned-definition derivations; the
//! host tests (`tests/f18b_sigframe_derivation.rs`) re-derive the
//! golden's 1440 so a constants edit can never silently drift.

#![no_std]

/// `FRAME_ALIGNMENT` (signal.c:86).
pub const FRAME_ALIGNMENT: u64 = 16;
/// `MAX_FRAME_PADDING` (signal.c:88).
pub const MAX_FRAME_PADDING: u64 = FRAME_ALIGNMENT - 1;
/// `MAX_XSAVE_PADDING` (signal.c:192).
pub const MAX_XSAVE_PADDING: u64 = 63;
/// `FP_XSTATE_MAGIC2_SIZE = sizeof(FP_XSTATE_MAGIC2)` (uapi
/// sigcontext.h:23; the `__u32` magic).
pub const FP_XSTATE_MAGIC2_SIZE: u64 = 4;

/// `sizeof(struct sigframe_ia32)` (asm/sigframe.h) =
/// `pretcode` u32 4 + `sig` int 4 + `struct sigcontext_32` 88
/// (uapi sigcontext.h:202: 4 u16-pairs = 16, di..ip 11×u32 = 44,
/// cs-pair 4, flags 4, sp_at_signal 4, ss-pair 4, fpstate/oldmask/
/// cr2 3×u32 = 12) + `struct _fpstate_32` 624 (uapi sigcontext.h:
/// 7×u32 = 28, `_st[8]` × `sizeof(_fpreg)` 10 = 80, status+magic
/// 4, `_fxsr_env[6]` 24, mxcsr+reserved 8, `_fxsr_st[8]`×16 = 128,
/// `_xmm[8]`×16 = 128, `padding1[44]` 176, padding2/`sw_reserved`
/// 48) + `extramask[1]` 4 + `retcode[8]` 8 = **732**. Selected as
/// `MAX_FRAME_SIGINFO_UCTXT_SIZE` because CONFIG_IA32_EMULATION=y
/// (signal.c:182; the worst-case arm comment :176-180).
pub const SIZEOF_SIGFRAME_IA32: u64 = 732;
/// `sizeof(struct fxregs_state)` (asm/fpu/types.h) = the 512-byte
/// FXSAVE area: 4×u16 8 + fip/fcs/foo/fos 16 + mxcsr/mask 8 +
/// `st_space[32]` 128 + `xmm_space[64]` 256 + `padding[12]` 48 +
/// union{padding1,sw_reserved}[12] 48 = 512.
pub const SIZEOF_FXREGS_STATE: u64 = 512;
/// `sizeof(struct fregs_state)` (asm/fpu/types.h) = 7×u32 28 +
/// `st_space[20]` 80 + `status` u32 4 = **112** (no trailing
/// padding in 7.3.9).
pub const SIZEOF_FREGS_STATE: u64 = 112;

/// `IS_ENABLED(CONFIG_IA32_EMULATION)` — reference-config mirror.
pub const CONFIG_IA32_EMULATION: bool = true;
/// `IS_ENABLED(CONFIG_X86_32)` — reference-config mirror (64-bit).
pub const CONFIG_X86_32: bool = false;

/// The legacy state-size decision of
/// `fpu__init_system_xstate_size_legacy` (fpu/init.c:180-199) —
/// the `fpu_kernel_cfg`/`fpu_user_cfg` max/default sizes BEFORE
/// any `fpu__init_system_xstate()` overwrite. `None` = the
/// no-FPU `sizeof(struct swregs_state)` arm (the math-emu era,
/// out of model for the caller).
pub fn fpu_init_system_xstate_size_legacy(feat_fpu: bool, feat_fxsr: bool) -> Option<u64> {
    if !feat_fpu {
        return None; // swregs_state: the math-emu era
    }
    if feat_fxsr {
        return Some(SIZEOF_FXREGS_STATE);
    }
    Some(SIZEOF_FREGS_STATE)
}

/// `fpu__get_fpstate_size()` (fpu/signal.c:511-529).
/// `max_size` = `fpu_user_cfg.max_size`; the xsave leg is
/// `use_xsave()`; the `fregs_state` leg is
/// `(IA32_EMULATION || X86_32) && use_fxsr()`.
pub fn fpu_get_fpstate_size(max_size: u64, use_xsave: bool, use_fxsr: bool) -> u64 {
    let mut ret = max_size;
    if use_xsave {
        ret += FP_XSTATE_MAGIC2_SIZE;
    }
    if (CONFIG_IA32_EMULATION || CONFIG_X86_32) && use_fxsr {
        ret += SIZEOF_FREGS_STATE;
    }
    ret
}

/// The `init_sigframe_size` computation (signal.c:218-223, less
/// the print): `MAX_FRAME_SIGINFO_UCTXT_SIZE + MAX_FRAME_PADDING
/// + fpu_default_state_size + MAX_XSAVE_PADDING`, rounded up to
/// `FRAME_ALIGNMENT`. `round_up()` (math.h) = the align-up.
pub fn max_sigframe_size(fpu_default_state_size: u64, max_frame_siginfo_uctxt: u64) -> u64 {
    let mut m = max_frame_siginfo_uctxt + MAX_FRAME_PADDING;
    m += fpu_default_state_size + MAX_XSAVE_PADDING;
    (m + (FRAME_ALIGNMENT - 1)) & !(FRAME_ALIGNMENT - 1)
}
